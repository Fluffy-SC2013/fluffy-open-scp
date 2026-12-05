# SimCity(2013) 多人接口 API 普查（2026-12-03）

> 后续运行期证据见 [2026-12-06 样本分析](simcity-multiplayer-runtime-evidence-20261206.md)：
> 实测 state 响应包含 gzip 状态及 11 个 v4 服务端增量；本样本 stamp 为 64 位，
> 不能直接沿用下文旧开发版 v3／32 位路径。该补充不代表私服或完整多人已经验收。

> 只读静态分析，未启动游戏。反编译源码根：
> `D:/ea-games/simcity_dev/new-cource/SimCity2013-source-tree/src`。
> 置信度：`★★★` = `CreateRequest` / `HandleResult` 直接证据；`★★` = UI JS、exe 字符串与调用链互证；`★` = 仅有路径字符串，消费方未闭合。
>
> 相关上下文：`know-mx78l92s-6ef6d333`（API 普查摘要）、
> `know-mx783j44-612ef63b`（服务器模型）、`know-mx783jl2-47dfec7e`（地址重定向/认证）。

## 0. 结论摘要

- 服务端模型是 **HTTP/REST + WebSocket** 的中心化状态/增量服务；没有原生 LAN/P2P/独立 dedicated server。
- **REST 核心 33 条**（账号/用户 7、Box/城市 10、增量 6、区域 10）；外围社交/市场/榜单/挑战/区域墙/遥测/更新约 30 条路径或家族。
- **WebSocket 线上 ID 8 个**：客户端上行 3 个（400/406/453），服务端下行 5 个（401/407/403/609/452）。
- 客户端模拟自己的城市，上传 play delta；服务器保存 Box 状态、提供 server delta 列表/下载/订阅，并把区域级变化推给其他客户端。
- 服务器地址来自 `Preferences.prop` 的 `scWorldRest/scWorldGame/scWorldSocket`，值是 **hex + 16 字节 XOR**；这是私服重定向的数据层入口，不需要改 EXE。

## 1. 传输与认证

### 1.1 地址来源

| 项 | 说明 | 证据 |
|---|---|---|
| REST base | `scWorldRest`，解码后当前为 `api.p05.simcity.com`；`SP::GetRestAPIURL` 使用 app property `0x8F5DC9C` | `SP/GetURL.c`、`SP/GetRestAPIURL.c`、`Preferences.prop` |
| 游戏服务 base | `scWorldGame`，当前同为 `api.p05.simcity.com`；`SP::GetServerURL` 使用 `0xCF76083` | `SP/GetServerURL.c` |
| WebSocket | `scWorldSocket`，当前为 `socket.p05.simcity.com` | `cNetWebSocketManager::CreateUrl` |
| 遥测 | `scWorldTelem`，当前为 `http://telemetry.simcity.com` | `Preferences.prop`、`cTelemetryTransaction` |
| HTTP/HTTPS | app property `232638768` 为真时 `http://`，否则 `https://` | `SP/GetURL.c` |
| 编码 | hex + 16 字节 XOR；解码 `SimCity.exe:0x67B170`，编码 `0x67B830`，key 在文件偏移 `0xD1EFDC` | exe 反汇编 |

当前 `Preferences.prop`：

```text
scWorldRest "6d74f76c687ce37964302160446f5a2e6f6bf3"
scWorldGame "6d74f76c687ce37964302160446f5a2e6f6bf3"
scWorldSocket "7f6bfd297d38f827276c627044764069787db0217721"
scWorldTelem "6470ea322263f9237235296e486f51792277f72f7b25a22e393a236e"
scWorldConnect 0
scOfflinePref 1
scOfflineLastPlayedBoxId 95
```

### 1.2 认证/会话

| 项 | 说明 | 证据 |
|---|---|---|
| Origin ticket | `cOriginManager::GetAuthTokenAsync` → `OriginRequestTicket` | `SC/cOriginManager/GetAuthTokenAsync.c` |
| session | `sessionID` 查询参数；`SP::cINetManager::SetSessionID` | `SC/cGameAppMode/HandleProtocolCommand.c` |
| 请求头 | `sessionid`、`User-ID`、`X-SimCity-Ajax-Cookie`、`X-Build-ID` | exe 字符串 |
| 登录端点 | `login.json`、`nlogin.json`、`logout.json`、`verify/%lld` | exe 字符串、UI JS |
| 用户资料 | `user.json` / `user/%s.json`，`GB::GetUserInfo` | `GB/GetUserInfo.c` |

私服侧只需要做**本地会话兼容层**：接受客户端带来的 session/User-ID/Origin ticket 字符串，返回本地 `user`/`boxes`，不向 EA 验证；不要把它用于绕过购买/授权。

## 2. WebSocket 协议

### 2.1 帧格式

```text
[uint16 messageID BE][payload bytes BE...]
```

所有整数大端。客户端收到帧后先 `ReadInt16`：

- 命中 active transaction 的 `mReplyOp` → 调 `HandleResponse`；
- 否则查 `mIncomingMessageHandlers[messageID]` → 调 `HandleResult`。

证据：`SP/cNetWebSocketManager/HandleReceiveJobFinished.c`、
`SP/cNetWebSocketManager/HandleSendJobFinished.c`、
`SP/cWebSocketDataTypeBase/iterator/WriteInt16.c`、`WriteInt32.c`、`WriteInt64.c`。

### 2.2 上行（客户端 → 服务端）

| ID | 名称 | payload | 回复 | 证据 |
|---:|---|---|---|---|
| 400 | 订阅 server delta | `uint16 400` + `uint32 boxID` | 401 | `GB/ServerDeltasRegister.c` ★★★ |
| 406 | 取消订阅 | `uint16 406` + `uint32 boxID` | 407 | `GB/ServerDeltasUnregister.c` ★★★ |
| 453 | UI JSON | `uint16 453` + 原始字符串（通常 JSON）；若 `mValueToSend` 非空再拼 JSON | 无（`mReplyOp=-1`） | `anonymous/cNetWebSocketSendUIJsonTransaction/Create.c` ★★★ |

UI 侧 `sendtowebsocket` 的典型 JSON：

```json
{"request":"<message>","guid":123,"action":"SUBSCRIBE"}
```

### 2.3 下行（服务端 → 客户端）

| ID | 名称 | payload | 客户端消费 |
|---:|---|---|---|
| 401 | 400 回复 | `int8 status` + `int64 boxID` | `HandleResponse` 只读取，不校验值 |
| 407 | 406 回复 | 同上 | 同上 |
| 403 | server delta 推送 | `int64 deltaId` + `int64 boxUID` | `cNetWebSocketHandlerServerDelta` → `DeltaManager::AddServerDeltaReq(boxUID, deltaId)` |
| 609 | BoxUpdate 推送 | `int64 boxID` | `cNetWebSocketHandlerBoxUpdate` → 内部消息 233827074 → `cGameManager` 按 boxID 标记 game |
| 452 | UI JSON 推送 | JSON bytes | `cNetWebSocketHandlerUIJson` → 内部消息 233827075 → `cGameUI::SendWebsocketEvent` → UI `socketMessage` |

注册表：`GB/NetWebSocketRegisterMessageHandlers.c`（403/609/452）。
内部消息 ID（非线上帧）：233827074（BoxUpdate）、233827075（UI JSON）、233827076（UI JSON transaction 内部 `mID`）。

### 2.4 订阅生命周期

```text
cManagedGame::DeltaStart
  → kGSModeFull + mOwned + 无本地 delta
  → StartDelta
  → ServerDeltasRegister(400, addToOnConnect=true)

连接重连
  → on-connect 事务自动重发 400

DeltaEnd
  → ServerDeltasUnregister(406)
  → 移除 400 的 on-connect 注册

收到 403
  → AddServerDeltaReq
  → cDeltaManager
  → ApplyServerDeltaStream
  → cEcoGame::AttachServerDelta

LoadGame
  → 先 Apply server deltas，再 Apply play deltas
```

证据：`GB/cManagedGame/DeltaStart.c`、`DeltaEnd.c`、`GB/cDeltaManager/*`、
`GB/cEcoGame/LoadGame.c`。

## 3. REST 核心（33 条）

### 3.1 账号/用户（7）

| # | 方法 + 路径 | 上行 | 下行 | 消费方 | 置信 |
|---:|---|---|---|---|---|
| 1 | `POST login.json` | `email`、`password`（具体编码待抓包） | 会话/用户 JSON | 原生登录流程 → UI session | ★★ |
| 2 | `POST nlogin.json` | Origin 登录参数 | 会话 JSON | UI `HandleOriginLogin` | ★★ |
| 3 | `POST logout.json` | session | 空/JSON | 会话清理 | ★ |
| 4 | `GET user.json` 或 `GET user/<id>.json` | 无 / user ID | 用户资料 JSON（`screenName` 等） | `GB::GetUserInfo` → UI `StartSession` | ★★★ |
| 5 | `GET user/<id>/boxes.json` | user ID（URL encode） | `{ "boxes": [ ... ] }` | `cGetUserBoxesTransaction` | ★★★ |
| 6 | `GET user/<id>/boxes/latest.json` | user ID | 最近 Box JSON | UI `LoadLatestBox` | ★★ |
| 7 | `GET user/<id>/avatar?w=&h=` | user ID、宽高 | 图片二进制 | `cGetUserAvatarTransaction` / UI avatar | ★★★ |

### 3.2 Box / 城市（10）

| # | 方法 + 路径 | 上行 | 下行 | 消费方 | 置信 |
|---:|---|---|---|---|---|
| 8 | `GET box/meta/getId?boxName=<name>` | box 名称 | **纯文本十进制 boxID** | `cGetBoxIDTransaction` → `GB::LoadBox` / `DeleteBox` | ★★★ |
| 9 | `GET box/<id>` | box ID | 二进制完整 EGB | `cDownloadGameTransaction` → `mGameStream` → `cEcoGame::LoadGame` | ★★★ |
| 10 | `GET box/<id>/state` | box ID | 二进制 state EGB | 同上（`mbStateFileOnly=true`） | ★★★ |
| 11 | `GET box/<id>?active=true` | box ID + `active=true` | 二进制 + active 语义 | `cDownloadGameTransaction`（`mbIsActiveBox`） | ★★★ |
| 12 | `DELETE box/<id>` | box ID | 空 | `cDeleteBoxTransaction` | ★★★ |
| 13 | `PUT box/<id>/metadata/<key>.json` | `<key>` + JSON body | 空 | `cSetJSONTransaction` / `GB::SetBoxAttachedInfo` | ★★★ |
| 14 | `GET box/<id>/region.json` | box ID | JSON `{ boxId, id, boxes:[...] }` | `LoadRegionGame` → `LoadBoxesFromRegionInfo` | ★★★ |
| 15 | `POST box/<id>/updateName/<name>.json` | `sessionid` 参数 | 空/JSON | UI `HandleCityRename` | ★★ |
| 16 | `POST box/queue/rollback` | `boxId` | JSON | UI `RollbackBrokenBox` | ★★ |
| 17 | `POST box/<id>/exit` | box ID | 空 | 仅字符串，消费方未闭合（legacy） | ★ |

`box/<id>/region.json` 的 `boxes[]` 元素字段（`LoadBoxesFromRegionInfo`）：
`id`、`uid`、`creatorId`、`creatorName`、`isClaimed`、`abandoned` 等。

### 3.3 增量（6，含 2 条 legacy）

| # | 方法 + 路径 | 上行 | 下行 | 消费方 | 置信 |
|---:|---|---|---|---|---|
| 18 | `GET box/<id>/serverdeltas/ids.json` | box ID | `{ "ids": ["<u64 decimal>", ...] }` | `cServerDeltaListTransaction` → `GetUID` → `AddServerDeltaReq` | ★★★ |
| 19 | `GET serverdelta/<id>` | delta ID | 二进制 server delta；响应头 `Content-MD5` | `cServerGetDeltaTransaction` → 循环 `AttachServerDelta`（`GetAvailable() >= 0x40`） | ★★★ |
| 20 | `PUT box/<id>/delta/<tick>` | 二进制 play delta；`Content-MD5`、`Content-Type: application/octet-stream`、`Content-Length` | 空 | `cUploadDeltaTransaction` → `DeltaManager::DeltaUploadFinished` | ★★★ |
| 21 | `PUT box/<id>/delta/session/<session>` | 二进制会话增量 | 空 | 仅字符串，消费方未闭合 | ★ |
| 22 | `GET box/<id>/serverdelta/<id>` | box ID + delta ID | 二进制 | 仅字符串，疑似 legacy | ★ |
| 23 | `GET bos/<id>/serverdelta/<id>` | 同上 | 二进制 | 仅字符串，疑似 legacy | ★ |

`cEcoServerDelta` v3 载荷：

```text
props
messages[]          // UTF-16 strings
packages[]          // { tradeID, UID, resources[{id, amount}], URL }
addOns[]
viewOnlyAddOns[]
```

证据：`GB/cEcoServerDelta/Read.c`、`Write.c`。

### 3.4 区域（10）

| # | 方法 + 路径 | 上行 | 下行 | 消费方 | 置信 |
|---:|---|---|---|---|---|
| 24 | `GET region/<id>.json` | region ID | 区域 JSON（template/name/boxes 等） | UI 区域地图/统计 | ★★ |
| 25 | `GET region/templates.json` | 无 | 区域模板 JSON | UI 创建区域 | ★★ |
| 26 | `POST region/tutorial.json` | 无/参数 | 教程区域 Box JSON | UI `CreateTutorialRegion` | ★★ |
| 27 | `POST region/tutorial/replay.json` | 无 | 同上 | UI `ReplayTutorialRegion` | ★★ |
| 28 | `GET regions/recommendations.json` | 无 | 推荐区域 JSON | UI 推荐区域 | ★★ |
| 29 | `GET region/<id>/messages.json?sessionid=` | region ID、sessionid | 区域墙消息 JSON | UI `cRegionWallUI` | ★★ |
| 30 | `POST region/<id>/message.json` | sessionid + 消息内容 | JSON | UI 区域墙发送 | ★★ |
| 31 | `POST region/<id>/invites.json` | `invitees` | JSON | UI 邀请玩家 | ★★ |
| 32 | `GET region/<id>/owner.json` | region ID | owner JSON | UI | ★ |
| 33 | `GET region/<id>/playingRegions.json` | region ID | 玩家所在区域 JSON | UI presence | ★★ |

## 4. REST 外围（约 30 条，按家族）

| 家族 | 路径/方法 | 上行 | 下行/消费 |
|---|---|---|---|
| 区域改名/订阅 | `POST region/<id>/updateName/...`；`region/<id>/subscriptions/*`、`user/subscriptions/*` | name / 订阅参数 | JSON → UI |
| 好友 | `GET/POST/DELETE user/<id>/friends.json` | `friendIds` | 好友列表 JSON → UI |
| 好友请求 | `GET user/friendRequests`、`GET user/friendInvites` | 无 | 请求列表 JSON → UI |
| Origin 同步 | `POST user/friends/origin.json` | 无 | 无 |
| 搜索 | `GET users/search/<term>.json` | `includeachievements` | 用户搜索结果 JSON |
| 邀请 | `GET user/invites`、`GET user/invitedCities`、`GET user/invitedRegions` | start/count | 邀请列表 JSON |
| 好友区域 | `GET user/friends/regions.json` | 无 | 好友区域 JSON |
| 通知跟踪 | `GET/POST user/notifications/<key>.json` | 无 | `date_updated` / 空 |
| 设置 | `GET/POST settings.json` | JSON | 服务器设置 |
| 市场 | `GET market/<resource>.json` | 无 | `marketResourcePrices` → UI 图表 |
| 市场历史 | `GET market/<resource>/resource/<id>/history.json?numberOfDays=` | `numberOfDays` | 历史价格 JSON |
| 榜单 | `GET leaderboards` / `GET leaderboard` | `userId, filter, ids, count, start` | 榜单 JSON |
| 挑战列表 | `GET challengeService/getChallenges` | 无 | `challengeResponse.challengeTransferObject` |
| 挑战详情 | `GET challengeService/getGlobalChallengeDetail` | `challengeId, startIndex, numberOfRecords` | 挑战 JSON |
| 区域挑战 | `GET challengeService/getRegionalChallengeDetail` | `regionId, challengeId` | 挑战 JSON |
| 区域挑战榜 | `GET challengeService/getRegionalChallengeLeaderboards` | `challengeId, startIndex, numberOfRecords` | 榜单 JSON |
| 成就 | `GET challengeService/getChallengeAchievements` | 无 | 成就 JSON |
| 区域墙 feed | `GET citylog/json/regionWallService/readFeed` | 无 | `feedResponse.feed` |
| 用户 feed | `GET citylog/json/userFeedService/readFeed` | 无 | feed JSON |
| 用户偏好 | `GET citylog/json/userPreferenceService/getUserPreferences` / `setUserPreferences` | 偏好参数 | `userPreferenceDto` |
| 成就授予 | `GET citylog/json/...` | `achievementId` | 无/JSON |
| 举报 | `GET gpsEventService/reportAbuseForName` / `ForRegionWall` / `ForBoxLayout` | persona、boxId、type 等 | `gpsServiceResponse` |
| 遥测 | `POST telemetryevent` | form-urlencoded | 空 |
| 遥测 Blob | `POST TelemetryBlob` | 二进制 + content type | 空 |
| 更新 | `GET/HEAD` data/package URLs | Range/headers | 文件流，非多人 |

## 5. 关键报文

### 5.1 `box/<id>/region.json`

```json
{
  "boxId": 123,
  "id": 456,
  "boxes": [
    {
      "id": 2,
      "uid": 1026,
      "creatorId": 1911777,
      "creatorName": "玩家名",
      "isClaimed": "true",
      "abandoned": "false"
    }
  ]
}
```

客户端按 `boxes[].id` 或 `uid` 匹配 `mCityBoxIDToLoad`，再调用 `LoadBoxState`。

### 5.2 `box/<id>/serverdeltas/ids.json`

```json
{ "ids": ["123456789", "123456790"] }
```

每个 ID：`GetUID(boxID, id) → AddServerDeltaReq(uid)`，随后通过 WS 403 或 `serverdelta/<id>` 拉取。

### 5.3 `serverdelta/<id>`

- 二进制；响应头 `Content-MD5`。
- 一个响应可包含多个 server delta，每个至少 0x40 字节头。
- 客户端循环 `AttachServerDelta`，直到剩余不足 0x40。

### 5.4 `box/<id>/delta/<tick>`

- PUT 二进制 play delta；必须带 `Content-MD5`。
- 服务端响应体为空。
- 私服第一版可按 `(boxID, tick)` 存 blob，不做合并。

### 5.5 `box/<id>/state`

- 二进制 EGB；`cEcoGame::LoadGame` 先 `Read` 初始状态，再应用 server/play delta。
- 私服可以直接返回本地 `state_file_*.egb`。

### 5.6 UI JSON（WS 452/453）

- 上行 453：`uint16 453` + 原始字符串/JSON。
- 下行 452：`uint16 452` + JSON。
- 客户端 `cGameUI::SendWebsocketEvent` 解析 JSON，设置 `socketMessage` 并投递 UI 事件。

## 6. 消费链

```text
REST box/<id>/region.json
  → cGameAppMode::LoadRegionGame
  → LoadBoxesFromRegionInfo
  → LoadBoxState(boxID)

REST box/<id> 或 box/<id>/state
  → cDownloadGameTransaction
  → mGameStream
  → cEcoGame::LoadGame(IStream*)
  → Read 初始 EGB
  → 循环 CheckForDelta / ApplyDeltaToState
  → UpdateToLatest + StartGameHandlers

REST box/<id>/serverdeltas/ids.json
  → cServerDeltaListTransaction
  → DeltaManager::AddServerDeltaReq(uid)
  → cDeltaManager
  → ApplyServerDeltaStream
  → cEcoGame::AttachServerDelta

REST serverdelta/<id>
  → cServerGetDeltaTransaction
  → 循环 AttachServerDelta
  → 同上

REST box/<id>/delta/<tick>
  → cUploadDeltaTransaction
  → DeltaManager::DeltaUploadFinished

WS 403
  → cNetWebSocketHandlerServerDelta
  → AddServerDeltaReq(boxUID, deltaId)

WS 609
  → cNetWebSocketHandlerBoxUpdate
  → post 233827074
  → cGameManager::HandleMessage
  → FindGameIndexByBoxId → 置 game 标志

WS 452
  → cNetWebSocketHandlerUIJson
  → post 233827075
  → cGameUI::SendWebsocketEvent
  → UI `socketMessage`
```

## 7. 未闭合/需抓包

1. **认证头**：`sessionid`、`User-ID`、`X-SimCity-Ajax-Cookie`、`X-Build-ID` 的发送位置和格式；`login.json` / `nlogin.json` / `verify/%lld` 的字段。
2. **453 的 payload 分隔**：`mDataToSend` 与可选 JSON 之间没有长度前缀；需确认是 NUL 分隔还是整帧就是 JSON。
3. **`box/<id>/delta/session/<id>`、`box/<id>/exit`、`box/<id>/serverdelta/<id>`、`bos/<id>/serverdelta/<id>`**：只有字符串，没有找到 transaction 类/消费方，疑似 legacy 或服务端路径。
4. **`Fbox/%u/region.json`**：很可能是 `box/%u/region.json` 前多了一个标志字符，不单独算接口。
5. **server delta 的 `boxUID` 与 raw `boxID` 的映射**：`GetUID` 做了映射，私服需保持 `boxID ↔ UID` 一致。
6. **UI 外围响应 schema**：只确认了顶层键（`marketResourcePrices`、`challengeResponse`、`feedResponse` 等），字段级 schema 仍需抓包。

## 8. Rust 私服 MVP 映射

第一版只需实现：

```text
REST:
  GET  /simcity/rest/user/<id>.json
  GET  /simcity/rest/user/<id>/boxes.json
  GET  /simcity/rest/box/meta/getId?boxName=...
  GET  /simcity/rest/box/<id>/region.json
  GET  /simcity/rest/box/<id>/state
  GET  /simcity/rest/box/<id>/serverdeltas/ids.json
  GET  /simcity/rest/serverdelta/<id>
  PUT  /simcity/rest/box/<id>/delta/<tick>
  PUT  /simcity/rest/box/<id>/metadata/<key>.json

WS:
  400/401 订阅
  406/407 取消
  403     server delta 推送
  609     box update 推送
  452     UI JSON 推送
  453     UI JSON 上行
```

这组接口目前只能作为兼容原型的候选范围，尚未证明足以进城或支持两客户端。play delta 与 server delta 格式不同，不能直接中继；外围接口返回空 JSON 或 404 是否影响进城也尚未验证。第二轮静态追踪与修正见第 11 节。

## 9. 证据索引

反编译源码（相对 `SimCity2013-source-tree/src`）：

- `GB/ServerDeltasRegister.c`、`GB/ServerDeltasUnregister.c`
- `GB/NetWebSocketRegisterMessageHandlers.c`
- `SP/cNetWebSocketManager/HandleReceiveJobFinished.c`、`HandleSendJobFinished.c`
- `GB/cEcoServerDelta/Read.c`、`Write.c`
- `GB/AddBoxDelta.c`、`GB/SetBoxAttachedInfo.c`
- `GB/cManagedGame/Update.c`、`DeltaStart.c`、`DeltaEnd.c`
- `GB/cEcoGame/LoadGame.c`、`Read.c`
- `SC/cGameAppMode/LoadRegionGame.c`、`LoadBoxesFromRegionInfo.c`、`HandleProtocolCommand.c`
- `SC/cGameUI/SendWebsocketEvent.c`
- `GB/cGameManager/HandleMessage.c`
- `anonymous/cDownloadGameTransaction/CreateRequest.c`、`HandleResult.c`
- `anonymous/cServerDeltaListTransaction/CreateRequest.c`、`HandleResult.c`
- `anonymous/cServerGetDeltaTransaction/CreateRequest.c`、`HandleResult.c`
- `anonymous/cUploadDeltaTransaction/CreateRequest.c`、`cUploadDeltaTransaction.c`
- `anonymous/cSetJSONTransaction/CreateRequest.c`、`cSetJSONTransaction.c`
- `anonymous/cGetBoxIDTransaction/CreateRequest.c`、`HandleResult.c`
- `anonymous/cGetUserBoxesTransaction/CreateRequest.c`、`HandleResult.c`
- `anonymous/cGetUserAvatarTransaction/CreateRequest.c`
- `SP/GetURL.c`、`SP/GetServerURL.c`、`SP/GetRestAPIURL.c`
- `SP/cWebSocketDataTypeBase/iterator/WriteInt16.c`、`WriteInt32.c`、`WriteInt64.c`

游戏侧：

- `D:/ea-games/simcity_offline/SimCity：Cites of Tomorrow/SimCityUserData/Preferences/Preferences.prop`
- `D:/ea-games/simcity_offline/SimCity：Cites of Tomorrow/SimCity/SimCity.exe`（0x67B170/0x67B830，key 0xD1EFDC）

## 10. 归档与复现边界

- fluffy-context 归档：
  - `know-mx78l92s-6ef6d333`：API 普查摘要
  - `know-mx783j44-612ef63b`：REST/WebSocket/Box/增量服务器模型
  - `know-mx783jl2-47dfec7e`：`scWorld*` 地址编码与认证头
  - checkpoint `ctx-mx783pe9-86171e56` / `snap-mx783peg-6b9297ad`
- 本机机器可读清单：`tmp/api-census-20261203/simcity-multiplayer-api-census.json`。
  按仓库 `.gitignore` 的“`docs/re/**/*.json` 导出证据只留本地”约定，不随本报告入库。
- 边界：本报告是静态反编译 + UI JS + exe 字符串普查，**没有启动游戏、没有抓包**。
  `★★★` 项可作为实现契约；`★★`/`★` 项在写 Rust 服务器前必须用一次运行期抓包确认，尤其是认证头、
  453 的 payload 分隔、server delta 的 `boxUID ↔ boxID` 映射，以及 `delta/session`/`exit`/legacy
  `serverdelta` 路径的真实消费者。

## 11. 第二轮：增量契约与私服边界（2026-12-03）

本轮直接复核现有 CodeDumper 反编译文件，未启动游戏、未抓包、未修改客户端配置。
以下是静态代码观察及其推论，不是运行期验收；未生成新的 REA Evidence ID。
反编译类型、虚表参数恢复不完全，不能把伪 C 的调用签名当 ABI 原型。
本节覆盖前文相冲突的初步结论。源码根仍同上，证据快照及 SHA-256 清单位于
`tmp/multiplayer-deep-20261203/evidence/` 与 `evidence-manifest.json`。

### 11.1 原生 REST 的认证头已定位

`SP/cNetManager/AddActiveTransaction.c:43–83`（EA `0x44F3D0`）在 transaction
创建请求后、交给 HTTPClient 前统一补头：

| 条件 | 发送内容 |
|---|---|
| 请求创建成功 | `Accept-Language`，值来自 `mAcceptLanguage` |
| `mUserID` 非空 | `User-ID: <mUserID>` |
| `mMachineID` 非空 | `X-Machine-ID: <mMachineID>` |
| `mSessionID` 非空 | `X-SimCity-Ajax-Cookie: sessionid=<mSessionID>` |
| `mBuildID` 非空 | `X-Build-ID: <mBuildID>` |

这里没有另加名为 `sessionid` 的请求头，也没有对 session 做 URL 编码；
某些接口自己的 query 参数不受此结论影响。这只覆盖通过该管理器发出的原生请求，
不能推广到 UI JavaScript 或 WS 握手。初稿第 1.2 节的头名称清单应按此收窄。
登录如何填充上述成员、Origin ticket 的请求字段仍未闭合。

### 11.2 WS 地址和身份传递不能沿用 REST 假设

`SP/cNetWebSocketManager/CreateUrl.c:23–37`（`0x44C920`）仅格式化
`ws://<address>` 或 `wss://<address>`；开关同 REST 的 app property `232638768`。
该函数没有附加 `/simcity/rest`、session query 或固定 WS 路径。
`SP/cNetWebSocketManager/Init.c:50–59` 设置通知目标、30 秒超时并向客户端虚表调用
传入 `SP::CookieHandler()`。这是共享 cookie 处理的线索，尚不能确认真实握手 Cookie。
私服 WS 入口路径与身份绑定需单独验证，不能假定 REST 的 Ajax-Cookie 头自动用于 WS。

### 11.3 GetUID 不是自定义 ID 映射；内部宽度要区分

`GB/cDeltaManager/GetUID.c:16–19`（`0x5DD480`）只有：

```text
return StrtoI32(boxId, base=10)
```

所以该实现的 UID 是 boxId 十进制文本的整数解释，没有哈希、查表或额外命名空间。
`AddServerDeltaReq.c`（`0x5E6E00`）使用 `unsigned int uId, unsigned int deltaId`，
按 box 分队列，并在当前队列内线性去重后尾插；没有排序。
`cServerDeltaListTransaction/HandleResult.c:90–105` 虽使用 `StrtoU64`，接收局部量
`iId` 却是 `unsigned int`，且 GetUID/虚表调用的反编译参数恢复有明显不一致。

结论：线上 int64 字段不代表客户端所有内部路径支持任意 64 位 ID；原型应先选小范围
正整数，并把 boxID、下载 deltaId、payload stamp 分开存储，不能因为数值相似就合并。
是否所有构建使用同一整数范围、溢出行为如何，仍需汇编或边界探针确认。

### 11.4 Content-MD5 是小写 hex，且上传不含本地 chunk 包装

证据链：

1. `cDeltaUploadTask/Process.c`（`0x5E4FD0`）状态 8 对 `mChunk->GetDataStream()`
   算 MD5；状态 9 对同一数据视图调用 `AddBoxDelta(..., mGameDeltaSimTicks)`。
2. `cChunk/GetDataStream.c:28–37` 用虚方法 `DataOffset/DataSize` 构建有界子流。
3. `cDeltaChunk/DataOffset.c:16–19` 返回 `mStreamOffset + 14`；
   `DataSize.c:16–19` 返回 `mSize - 14`。
4. `cMD5Stream/Result.c:29–32` 调用 `MD5HashAsString`；
   `GB/MD5HashAsString.c:26–27` 对 16 字节逐个 `%.2x` 输出。
5. `cUploadDeltaTransaction/CreateRequest.c:22–29` 在 MD5 非空时写入 `Content-MD5`。

因此当前上传链发送的是 chunk 的数据区，排除了本地 14 字节包装；Content-MD5
值为 **32 字符小写十六进制**，不可按常见的 Base64 MD5 约定实现。
初稿“必须带 MD5”也需限定：客户端代码允许空 MD5 时不写头；服务端是否强制要求未知。
下载方向是否以完全相同编码校验仍需继续追踪，不能仅由头名推定。

### 11.5 成功响应会释放客户端重传责任

`cDeltaManager/HandleMessage.c:28–30` 从事务结果码是否为 0 得到 success，
随后以 box/delta ID 调 `DeltaUploadFinished`。
`DeltaUploadFinished.c:45–53` 只接受匹配的任务、delta ID 与上传状态 9，转交 success+3。
`cDeltaUploadTask/Process.c` 状态 9 收到成功通知后：

- 将本地 chunk 状态写为 1；
- 调 retry policy 的 Success，推进到 chunk 末尾；
- 状态 10 调 `cMultiFileStream::Purge`，在 upload-only 情况下还可删除空流。

失败通知则进入 retry policy 的 Failure/ShouldWait 路径，重新尝试上传。
这里的 success 是客户端事务结果，尚未还原 HTTP 状态码到结果码的全部映射。

**实现推论**：兼容服务必须在可靠保存后才确认成功；重复上传需要幂等处理。
可从 `(boxID, tick, body hash)` 建立接收记录，同 key 不同 body 应保留冲突证据。
这是建议的存储策略，尚不能宣称等同于官方并发、锁或回滚规则。

### 11.6 play delta 与 server delta 是两种格式，并由 stamp 关联

| 层 | 直接观察 |
|---|---|
| play delta | `ApplyDeltaToStateInternal.c:205–221` 要求四个大端 `0xA5A5A5A5`，再经 `SP::DecompressStream` 读取 version、gameInstance、gameScriptsVersion、simTicks |
| play 版本/身份 | 同函数检查版本范围 11–24 的反编译表达式，并核对 `gameInstance == mScripts->ID()`；不能跨城市/脚本身份任意回放 |
| server delta | `cEcoServerDelta/Write.c:40–52` 写大端 version=3、stamp、property list；随后 messages、packages、addOns、viewOnlyAddOns |
| server 可选包装 | `cEcoServerDelta/Read.c:75–87` 识别四个 `0x69696969` 后再读版本，尾部尝试读取四个 `0x96969696`；Write 本身不写这层 marker |
| 入队去重 | `AttachServerDelta.c:58–105` 读取后只接受非零 stamp，并排除当前待应用队列中相同 stamp |
| 回放依赖 | `ApplyDeltaToStateInternal.c:1507–1562` 的 `kLogActionApplyServerDelta` 从 play log 读取 stamp，寻找对应 server delta，非空则 `AddDelta` 并 Clear；找不到有效非零 stamp 时返回 7 |

server delta 的 v3 消息字符串是“32 位长度 + UTF-16BE 单元”，package URL 是
“32 位字节数 + 原始字节”；tradeID、UID、资源 ID/amount 都以 32 位字段读写。
property list 的内部编码没有在本轮展开，尚不足以独立编写完整序列化器。

初稿把 `GetAvailable() >= 0x40` 称为“每个至少 0x40 字节头”不成立：
`cServerGetDeltaTransaction/HandleResult.c:62–65` 的 0x40 是循环进入阈值；
`cEcoServerDelta::Write` 的固定开头只有 version 与 stamp，后面是变长内容。
不能据此给服务端包添加一个假定的 64 字节头。

**实现推论**：历史 play log 的恢复依赖对应 server payload 的保留与提前加载。
仅保存最新 state 或仅保存 play blobs，均未证明足够；不能把 play blob 作为 server
delta 原样发给另一客户端。stamp 去重也仅证实当前队列范围，不能宣称永久 exactly-once。
跨城资源交易、统计聚合及官方 server delta 生成规则仍未还原。

### 11.7 453 没有自动插入 NUL 分隔

`anonymous/cNetWebSocketSendUIJsonTransaction/Create.c:35–76`（`0x5DD100`）
先写 453，再按 `mpEnd-mpBegin` 写 `mDataToSend`，然后按 JSON 文本长度写可选 JSON。
两段之间没有自动写 NUL 或长度前缀，也没有复制字符串末尾的隐含终止符。
因此不应再把“编码器是否添加 NUL”列为待抓包事项。
调用方是否主动把分隔字符放在第一段，以及哪些路径同时提供两段，仍待追踪；
不能直接断言所有 453 整帧总是单个合法 JSON。

### 11.8 修订后的实现顺序与验收缺口

| 阶段 | 可以推进的工作 | 通过标准 / 未闭合项 |
|---|---|---|
| A：协议存储探针 | REST 接收/读取、WS 订阅确认、ID/MD5 记录 | 用离线输入验证字节保存、重复请求与失败保留；尚非进城 |
| B：单客户端恢复 | 完整 state + 有序 play history + stamp 所需 server payload | 用户启动后，存储、退出、再次加载恢复同一状态；认证/初始请求序列未抓取 |
| C：双客户端区域 | 每城独立状态，生成对应目标城的 server delta | 需还原跨城业务和 stamp 分配；纯 blob 中继不足以作为完成标准 |

本轮闭合：原生 REST 通用头、GetUID 实现、上传 MD5 编码与数据边界、453 自动分隔问题。
部分闭合：上传成功/失败和清理链、server/play stamp 回放依赖。
仍未闭合：登录 schema、WS 握手身份、HTTP 状态码映射、server delta 生成与回收、
城市占用/并发冲突、bootstrap、外围响应的必需性、两客户端运行期流程。
本轮仅文档与证据归档，无产品代码变更，未运行构建或游戏回归。

## 12. 第三轮：仅静态分析与英文社区交接

用户目前没有可启动多人的游戏环境；后续调查继续静态推进，不把抓包作为当前工作的前置条件。
英文方法、观察、可实现范围及社区求助材料见
[community brief](simcity-multiplayer-community-brief-20261203.md)，内含可直接粘贴的 Discord 短帖。

新增直接证据（相对同一源码根）：

- `SP/cWebSocketClient/HandshakeWriteHeader.c`（`0x489320`）：发送
  `Sec-WebSocket-Version: 8`，按 URL 组装路径，并显式以 host/path 调共享 cookie handler
  添加普通 `Cookie`。不是沿用 REST 的 Ajax-Cookie 头。是否与现代服务器库互通尚未测试。
- `SP/cCookieHandler/AddCookiesToHeaders.c`（`0x451800`）：选择匹配 cookie 并生成请求头；
  登录阶段的 cookie 名称和值仍未确定。
- `SP/cWebSocketClient/HandshakeValidate.c`（`0x487390`）：要求 101 与正确的
  SHA1/Base64 accept 值；`HandshakeReceive.c` 还把响应头送回 cookie handler。
- `SP/cWebSocketClient/CreateHeader.c`（`0x484F50`）与 `EncodeDataToBuffer.c`：
  上行设置 mask 位并实际掩码；不能据此省略 version 8 的握手兼容检查。
- `GB/cDeltaManager/ServerDeltaDownloadFinished.c`（`0x5E1AB0`）保存响应 MD5，
  `cServerDeltaDownloadTask/Process.c`（`0x5E6750`）状态 8 将数据区算出的 hex 字符串
  与该字符串直接比较，相等才进入状态 9，不等转状态 5。因此后台下载链的 MD5 编码也已闭合。
- `SP/cNetManager/HandleTransactionResult.c`（`0x44FFE0`）以 transaction handler
  返回值形成事务成功/失败消息。必须选对匿名命名空间：上传链的
  `anonymous/cUploadDataTransaction/HandleResult__2.c`（`0xa23e81cb`，`0x5DA630`）
  仅 resultCode=0 返回成功；同名另一实现不能替代。HTTP 状态到 resultCode 的完整映射仍待还原。

本轮证据快照与哈希清单：`tmp/multiplayer-community-20261203/`。
没有启动游戏、改配置、访问线上服务或实现服务器；能力矩阵指可开始实现的范围，不代表已完成或验收。
