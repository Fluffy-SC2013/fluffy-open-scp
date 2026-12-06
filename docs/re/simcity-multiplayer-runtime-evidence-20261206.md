# SimCity 多人运行期样本分析（2026-12-06）

本轮读取社区提供的抓包、脱敏响应及一份真实 `application/simcity-box` 响应。
格式检查和编解码回归均为离线操作；没有完成私服登录、城市回放或跨城交易验收。
游戏只能由用户启动。本轮不处理本机网络问题，不继续运行已撤回的代理或内存扫描采集器。

此前仅有静态普查，见 [API 普查](simcity-multiplayer-api-census-20261203.md) 和
[社区交接说明](simcity-multiplayer-community-brief-20261203.md)。以下实测事实补充这些文档，
其中当前样本的 v4 增量格式不能套用旧开发版的 v3 读取器。

## 证据与边界

原始数据保存在项目 `tmp/`，不提交城市内容、账号资料、密钥或明文抓包。

| 文件／层次 | SHA-256 或范围 |
| --- | --- |
| 原始城市响应体，216,881 字节 | `8789ba280f1c6fb4294a83597555ba7f718c44a69f89cacdfc538e366b8f5169` |
| 首个 gzip 解压结果，2,247,654 字节 | `ac4e697fc0f5f42d7212c87ece8eb49d95b47f8a513571af7ee80c4a05923f21` |
| 增量尾部，2,860 字节 | `1d93b74cda98be629e4b41b04b8fc75045c4490b1642a0d549bef6ad4f03d371` |
| 明文采集记录 | 12 条连接、163 条通过 TLS HMAC 校验的记录、268,254 字节应用明文 |

只有部分连接解密成功；已接受连接中仍有 6 条记录未通过校验，未把它们当作明文使用。
脱敏索引可能含抓包缺口，不能据此声称观察到完整启动顺序。

可复核的本机文件：

- `tmp/multiplayer-research-samples-20261206/inspect_sample.py`、`verified-format.json`。
- `observed_delta_v4.py`、`check_delta_codec.py`、`codec-validation.json`（同目录）。
- `response-contracts.json`、`market-price-properties.json`（同目录）。
- `tmp/multiplayer-tls-compat-20261206/verified-findings.json`。

## 状态下载包含压缩状态和服务端增量

观察到的请求路径为 `/simcity/box/<脱敏ID>/state`，响应 HTTP 200，
`Content-Type: application/simcity-box`，未设置 HTTP `Content-Encoding`。
gzip 是响应体内部的数据格式，不能仅依赖 HTTP 编码头识别。

这个响应体的布局为：

```text
0 .. 214020       一个完整 gzip member，CRC 校验通过
214021 .. 216880  11 个带边界标记的 v4 server-delta 结构
```

因此不能把整个响应交给要求尾部只能有 gzip member 的解压器，也不能丢弃解压器的
`unused_data`。Python `gzip.decompress` 会因 gzip 后出现 `0x69` 标记而拒绝整个输入；
逐 member 读取可以保留实际增量尾部。

项目现有 `sc_properties::region_state::read_state` 成功读取解压后的 v17 状态子集：
33 张 128×128 地图、51 个单位、243 条曲线；该读取器执行地图求和检查。
它只读取地图／单位／路径子集，不能由此宣称全部模拟状态或加载回放已验证。

## 本样本的 v4 增量字段

所有整数按大端读取。11 个块都符合下列布局，完整消耗 2,860 字节：

```text
16 bytes  0x69 重复
u32       version = 4
u64       stamp
u32       property count = 10
repeat:
  u32     property ID
  u16     variant kind = 9
  u16     flags = 0x8000
  4 bytes scalar payload
u32       message count = 0
u32       resource-package count = 0
u32       add-on count
u32[]     add-on IDs
u32       view-only add-on count
u32[]     view-only add-on IDs
16 bytes  0x96 重复
```

这是当前样本支持的子集，不是完整的通用 v4 序列化契约。标量在本样本中均为正数；
编解码探针保留其原始 32 位位模式，不据此推广所有 variant 的符号／数值语义。
消息和资源包均为空，尚不能证实非空部分是否与旧版布局完全相同。

stamp 从 `4938930845` 增至 `4939135343`，11 个值严格递增且全部超过 `u32::MAX`。
32 位截断会丢失本样本的线上数据；但本轮没有证明 stamp 的时间单位、分配算法，
也没有建立 stamp 与下载 delta ID、城市 tick 的等价关系。

离线检查：11 个块分别和整体重编码后均与原始字节一致；将重编码尾部接回未改动的
gzip member，完整 HTTP 响应体仍逐字节一致。截断、额外字节、坏标记、错误版本、
负值和溢出 stamp 均被拒绝。这是字节层验证，不是客户端应用增量的运行期验证。

## 10 个属性的登记名称是市场买入价

以下名称逐项来自只读查询 `docs/packages/database_main.s3db` 的 `Properties(id,name,comments)`。
它是 SimCityPak 属性描述数据库，属于名称映射证据；本轮没有在旧开发版源码导出中
找到这些属性的直接字面量消费方，价格的单位／比例及官方价格生成算法仍未知。

| 属性 ID | 描述数据库中的名称 | 11 块内不同值数量 |
| --- | --- | ---: |
| `0E012450` | `kPropscCoalBuyPrice` | 4 |
| `0E01245A` | `kPropscOreRawBuyPrice` | 5 |
| `0E012454` | `kPropscAlloyBuyPrice` | 7 |
| `0E012456` | `kPropscElectronicsBuyPrice` | 4 |
| `0E016E82` | `kPropscComputerBuyPrice` | 1 |
| `0E016EA0` | `kPropscTelevisionBuyPrice` | 1 |
| `0E01245E` | `kPropscFuelBuyPrice` | 4 |
| `0E01245C` | `kPropscMetalBuyPrice` | 5 |
| `0E012452` | `kPropscPlasticBuyPrice` | 5 |
| `0E012458` | `kPropscOilCrudeBuyPrice` | 4 |

据名称和变化值，可将这批负载作为市场买价同步样本研究；不能将其当作跨城赠款、
资源交付或通勤／服务回执。该样本完全没有非空 message/resource-package 案例。
即使属性值不变，不同 stamp 的块也可能有资源列表差异，不能仅按属性表去重。
view-only 列表数量依次为 0、14、18，之后保持 18；不能直接认定这是用户安装 DLC 的变化。

## 用户、区域与城市标识必须分开

同一份脱敏响应内可以比较一致别名；不同导出的随机盐不同，不能跨文件集直接连接别名。

本样本区域为 4×4：`boxes` 恰好等于 `claimedBoxes + unclaimedBoxes`，数量为 5+11。
`boxes[].x` 唯一覆盖 0..15；每行 `uid` 等于 `map.cities[x].uid`。
因此这里的 `x` 表现为槽位索引，不是已经证明的世界坐标。

- 城市 `id` 是整数，`uid` 是字符串；16 行中两者的实际值均不同。
- 已认领城市 `resources.*.boxId` 对应其城市 `id`，不对应 `uid`。
- 区域 `id`、区域 `boxId` 与所有城市 `id/uid` 在本样本中均不相同。
- 这些身份不能因为都叫 ID 就合并；仍需原始请求证据确认各端点使用哪一个标识。
- 当前用户拥有一个城市槽位；区域创建者是另一个用户。区域创建权不能代替城市拥有权。

11 个未认领城市省略 `creator`、`creatorId`、`creatorName`、`description`、`name`，
不是发送这些字段的 null 值；其 `resources` 为 `{}`。已有城市的资源展示项包含
`simoleonsForFrontEnd`、`total_Residential`、`simoleons`、`mayor_Rating`。

## JSON 类型与错误处理

包含 `message/success/type/waitTime/user` 的响应是登录形状的候选，但对应请求未完整解析，
不能把端点名称或登录请求字段列为已闭合。嵌套 `user` 与 `GET /simcity/rest/user.json`
的身份字段一致；两份资料的 `isOnline` 和 `lastLogin` 有差异，不能默认为同一时刻快照。

以下字段在真实响应中是**字符串**：`success`、`isOnline`、`canChat`、`isClaimed`、
`abandoned`、`isFriend`、`isTutorial`、`offensive`、`sandbox`。
原始字符串值已脱敏，本轮没有据别名猜测其 true/false 字面量，不能使用一般语言的
非空字符串真值规则代替协议解析。

另一个响应是 HTTP 200，但正文包含 `errorCode: 400`。HTTP 状态成功不能替代业务结果判定；
该响应的请求未完整解析，不能把它推广为任意端点都必须遵守的统一错误 schema。

## TLS 与采集方式的结论

被动样本中 141 个已解析 ServerHello 选择 TLS 1.0／`0x002F`；18 个完整 ClientHello 无 SNI。
本机对相同上游 IP/端口的无账号握手探测也成功协商了 TLS 1.2，因此不能说服务端只支持旧 TLS。
EA 自签发证书链、严格 CA 属性检查、按 IP 校验名称均在本机复现兼容障碍；
这些不是原失败代理缺失的确切异常，也不是客户端证书固定的证据。

发生系统无响应的采集器继续撤回。一次成功生成数据不构成系统稳定性通过，
不再要求社区复现，不因本机新装正版而自动启动游戏。

## 可以继续离线推进与仍缺的证据

可以离线维护状态响应拆分、当前 v4 子集的无损编解码、市场价格字段夹具，
以及身份命名空间／响应类型检查。现有内容不足以宣称兼容服务器可登录或可进城。

尚缺完整登录请求和会话绑定、WS 消息及重连、保存上传与恢复的匹配 play history、
非空 server-delta 资源包／消息、跨城交易和服务生成规则、并发占用／认领冲突的运行期证据。

## 本机正版已启动后的被动抓包

用户进入亚洲 2 多人区域页后，本机 `Get-NetTCPConnection` 将 PID 32816 的连接
对应到 `34.246.92.242:2001`、`34.246.92.242:443`、`23.59.252.201:80`
及本机回环端口 3216。连接归属证据保存在
`tmp/multiplayer-capture-20261206/connections.json`。

随后使用 Wireshark 的 `dumpcap` 在 WLAN 被动抓取上述两个远端 IP，限时 50 秒。
用户应请求进行了选中另一座城市、打开信息后返回的操作；没有逐操作时间戳，
不能将某个包直接认定为该操作的业务请求。

- 文件：`tmp/multiplayer-capture-20261206/live-01.pcapng`。
- SHA-256：`715b3513f99be73fdb0e449b2e63427206bc53deb96fcd469ca7f393e8cc9e8a`。
- 共 44 个包，dumpcap 报告接口接收 44、丢弃 0。
- 2001 连接共 11 个 TCP 包；有双向 TLS application-data 记录，记录头为
  `17 03 01`。这说明本段业务负载加密，不能直接读取城市 JSON 或 WS 消息。
- 本段没有握手，不能由记录层版本字段推断本连接实际协商版本／密码套件。
- 80 端口连接在本段没有 TCP payload，不能将其认定为已取得明文 API。
- 443 端口可见客户端 TLS alert 重传，未观察到对端响应；未解释其根因。

本轮只证明本机正常会话可用 Wireshark/Npcap 被动抓包，尚未取得新业务明文。
未改游戏配置、未启动或重启游戏、未运行已撤回的代理或内存采集器。
后续需覆盖新连接握手并解决安全稳定的明文获取，才能闭合请求／响应契约。

## Rust SDK protocol 实测

以独立 Cargo 消费者调用 `openscp_sdk::protocol::websocket`，使用本地 SDK 0.3.0
和 `sc-protocol` 0.1.0，关闭 SDK 默认特性，只启用 `protocol`。探针与可重放命令所需
的输入放在 `tmp/protocol-sdk-20261206/`，城市样本沿用上文核验过的本地文件。

| 输入 | 实际结果 |
| --- | --- |
| 按静态契约独立构造的 18 字节 `403` 消息 | 识别为 `ServerDelta` 通知，重编码逐字节相同 |
| 正版 2001 连接的 37 字节 TLS TCP payload | 返回 `Unknown`，仅原样保留 |
| 216,881 字节真实 `application/simcity-box` HTTP body | 返回 `Unknown`，仅原样保留 |
| 2,247,654 字节解压状态及 2,860 字节 v4 增量尾部 | 分别返回 `Unknown`，仅原样保留 |

`cargo test --locked -p sc-protocol` 与 `cargo test --locked -p openscp-sdk
--no-default-features --features protocol` 均通过（各 3 条集成测试和 1 条文档测试）。
8 个已知消息 ID 的覆盖来自静态契约向量。`403` 只解析通知中的标识，未解析真实
v4 增量块。`Unknown` 可无损保存任意输入，其往返成功不能当作格式识别。
另用 `sc-properties` 的状态读取器重跑真实解压状态，仍为 v17、33 张地图、51 个单位、
243 条曲线。SDK `protocol` 没有 HTTP/TLS 层、状态容器或 v4 增量解码入口。

本机 Frida 完成一次模块和导出枚举后已卸载。游戏仍为同一 PID 且 Windows 报告响应正常。
看到 SSPI 相关导出，但没有调用证据表明游戏多人连接使用它们。本次没有安装钩子、读取
会话密钥或取得业务明文。此前 45 秒的 `live-02.pcapng` 记录了同一条 2001 连接
上的 3 个包，零丢包，无握手。真实 WS 应用帧仍缺样本。

90 秒的 `tmp/protocol-sdk-20261206/live-03.pcapng` 共 363 个包，零丢包，SHA-256 为
`6f4f76ff2d78cae3e6e10d77aa32791f57afd62c10152ffcaf73f8a3544857cd`。
本机 443 端口连接捕获 7 个 ServerHello，均选择 TLS 1.0 与 `0x002F`。
2001 端口仍是同一条连接，19 个包仅见应用数据和 TCP 控制流量，没有新握手。
443 的握手参数不能直接代入 2001 的应用数据，也不能确定是由哪个 UI 操作触发。

## 城市槽位操作窗口

用户准备进入城市槽位时启用被动抓包。SimCity PID 32816 有 10 条已建立的连接指向
`54.217.162.25:443`，另有此前的 `34.246.92.242:2001` 长连接。第一段按旧端点
过滤，共 71 包。观察到新端点后开启第二段，共 1,260 包。两段时间重叠，抓包器均报告
零丢包。`tmp/city-entry-20261206/city-entry-expanded.pcapng` 的 SHA-256 为
`14be97c5b0f51b0fa8b5188cf9b9f6b278656366c0fdc330f9e0da33f624c6fe`。

扩展样本中目标 443 端口有 66 个 ServerHello，均选择 TLS 1.0 与 `0x002F`。
至少两条连接各收到约 58 kB 的 TCP payload，其中包含 TLS 记录，不是 HTTP 正文大小。
2001 端口没有新 TCP 握手。样本缺少明确的加载完成时间和业务明文，无法区分状态下载、
资源下载与其它请求。再次采集城市进入过程时应从操作前覆盖两个远端并记录 UI 时间点。

用户随后确认已进入 CityBox。确认后采集了 20 秒的 `city-idle.pcapng`，共 313 包，
零丢包，SHA-256 为 `095e6fc29f0413b0426f565e6cf59ca882dba151bab73a8ff5d4ab164428f1cc`。
同一 443 端点在城内仍有 19 个 ServerHello，故出现握手不能作为进城特征。排除 Wireshark
标为重传的数据段后，443 下行 TCP payload 从进入窗口的 274,227 字节（55 秒）降至
城内窗口的 14,508 字节（20 秒）。2001 下行 payload 分别为 435 和 0 字节。
两个窗口长度不同，这些统计仅用于确定下一轮取证优先观察的连接，不能识别 HTTP 请求类型。

## CityBox 状态读取与现有 SDK 复用

独立消费者使用 SDK 0.3.0 的 `save` 和 `properties` 特性，实际解析上文 SHA-256
为 `8789ba280f1c6fb4294a83597555ba7f718c44a69f89cacdfc538e366b8f5169` 的 CityBox
正文。探针位于 `tmp/citybox-sdk-20261206/`，没有修改 SDK 公开接口。

- `format::probe` 将完整正文识别为 gzip 签名。`Save::parse` 正确拒绝 gzip 后的额外数据。
  单 member 解压器在字节 214,021 处结束并保留原始尾部，避免把增量混入独立存档。
- `Save::parse` 接受拆出的 gzip member，保留原始压缩字节。`Snapshot::parse` 可直接借用
  已解压的字节，检查 v17 头部、地图限制和校验和，适合快速批量排查。`properties::region_state::read_state`
  进一步给出 51 个单位及 243 条曲线。两个读取器对 33 张地图的 ID、尺寸和所有单元格值一致。
- 2,860 字节尾部按独立 Rust 探针完整读出 11 块 v4，全部时间戳保留 64 位。探针拒绝坏 gzip CRC、
  解压超限、截断增量、未知版本及非空消息段。只支持已观测的标量属性和空消息／资源包子集。

可复跑：`cargo run --offline --manifest-path tmp/citybox-sdk-20261206/Cargo.toml -- tmp/multiplayer-research-samples-20261206/city-state-response.bin`，运行前将 `TMP` 与 `TEMP` 指向探针目录。

最先适合放入 `sc-protocol` 的是有大小限制的 CityBox 容器拆分入口，返回 gzip 原始范围和原样
尾部，让调用者选择用 `sc-save` 检查状态或保存原始字节。独立存档仍应拒绝尾部，不改变
`Save::parse` 的契约。v4 解码可随后作为显式的受限读取器，未知结构返回可区分的错误，待有
非空消息／资源包样本再扩展。JSON 消费者要等稳定的请求响应契约，WebSocket 现有解码器等完整的
线上应用帧验证。保存原型宜先持久化提交的原始字节，避免用 `write_state` 对不完整的状态模型
重序列化。此次没有运行游戏内重放、保存上传或跨客户端同步。

`openscp_sdk::protocol::citybox::decode_state_body` 现已提供容器拆分。上面的 Rust 探针
改用该入口复测真实样本，gzip member 和尾部拼接结果与原响应逐字节一致，存档检查和
v4 探针结果一致。v4 仍由研究探针读取，SDK 接口仅返回原样尾部。

## Dawn 接入点核对

Dawn 当前由 `dawn-app/src/scmod.rs` 选定正版或已有地图运行时的可执行文件，再调用
`dawn-sdk/src/game.rs::launch_game`。后者通过 SDK `LaunchPlan` 构造主页或 `-loadBox`
参数，保留目标可执行文件与工作目录。`sc-launch::Options` 现有更新控制和用户标识选项，
没有服务端地址参数。`Preferences.prop` 的三类地址来自静态调查，尚未在该启动路径证明
实际生效。

首个接入试验使用隔离的测试配置及自有端点。通过 Dawn 启动前后分别观察实际进程连接，
分别证实 REST、状态及 WebSocket 移到预期端点，以及正常证书校验和退出后的配置恢复。
在观察到真实连接前，Dawn 命令行可以生成不代表测试端点生效。此次仅核对 Dawn 源码，
未改动其工作树或正在运行的游戏。

## 开发顺序与服务端载荷缺口

当前优先级是加密连接与应用载荷取证 → 服务端载荷契约 → 独立模拟服务端与 SDK
公共能力 → Dawn 集成。上节的启动器接入记录留作最后一阶段的背景。

| 顺序 | 服务端任务 | 当前可复核的证据 | 放行条件 |
| --- | --- | --- | --- |
| P0 | 还原传输与请求时间线 | 本机有 443 的 ClientHello/ServerHello 和 2001 的加密应用流；两者尚不能互相替代。历史导出里仅部分连接有已验证明文 | 在自有测试端点取得同一会话的握手、完整应用消息及收发方向；一份可共享记录能关联进城各阶段，不包含凭据 |
| P0 | 定型进城读路径 | 地区 JSON 有实测字段类型和身份关联；CityBox 有真实 gzip 状态和 11 个 v4 增量，SDK 已验证容器拆分 | 匹配区域、城市状态、增量查询和 WS 订阅的请求与响应；记录媒体类型、长度、业务状态、资源标识和顺序 |
| P0 | 定型提交与重放 | 静态证据区分客户端 play delta 和服务端 server delta；play log 可按 stamp 引用后者 | 一份配对夹具包含初始状态、上传体和回执、依赖的 server delta、之后返回的状态，验证退出后恢复 |
| P1 | 模拟服务端首件 | 读路径可先用自有测试夹具和原样状态做本地验证 | 独立测试客户端通过读取、写入、重启重载和重复提交检查；存储由服务端负责，SDK 提供可重用校验、编解码和身份类型 |
| P1 | 双城同步 | 8 个 WebSocket 消息 ID 有静态契约测试；已观察的 v4 只有市场属性，消息和资源包为空 | 捕获真实通知、重连补拉及非空增量实例，再验证两城同步；跨城交易需要独立行为证据 |
| P2 | Dawn 与部署集成 | 现有启动路径已定位；这不是协议或状态契约证据 | 服务端和 SDK 先通过独立验收，再接房间管理与启动，最终验收 Docker 和局域网 |

采集证据按连接记录端点、方向、时间、协商版本和重组边界。按应用请求记录方法、脱敏路径、
HTTP 与业务结果、载荷长度和散列，以及同一导出内可关联的标识别名。仅从静态代码推断的字段
或未覆盖的分支保留为假设。首个优先夹具是同一会话的进城读链与订阅通知，随后是保存回执
和重放依赖。不会用两组无法关联的样本拼出一条声称经过实测的时序。

### P0 传输证据复核与本地对照

按 TCP stream 配对 ClientHello、ServerHello 和双向 TLS application-data，结果如下。
这里的配对只标记可见的记录，不表示已解析应用消息，也不计作完整的握手状态机校验。

| 窗口与远端 | TCP 流 | 双向 Hello 与双向应用记录同时可见 |
| --- | ---: | ---: |
| `live-03` 的 `34.246.92.242:443` | 7 | 7 |
| 进城扩展窗口的 `54.217.162.25:443` | 75 | 64 |
| 城内对照的 `54.217.162.25:443` | 19 | 17 |
| 上述窗口的 `34.246.92.242:2001` | 各出现同一条既有连接 | 0 |

历史事故导出 `20261206-031326-a85bd6` 的结构索引仅有两条 HTTP 方向记录，没有同流
请求与响应配对，也没有 101 响应。另有一个 88 字节 `application/octet-stream` 历史
响应记录，缺少匹配请求，不标记为 play delta、server delta 或确认回执。

在本机回环地址做独立 TLS 1.2 对照。测试客户端信任专用本地证书并校验地址，只为自己的
会话生成密钥日志。同一份抓包在未提供该日志时没有可解析 HTTP 行，提供测试日志后，
TShark 在同一 TCP 流恢复 `GET /fixture/state` 与 HTTP 200。该对照验证了分析流水线，
尚未覆盖正版客户端、TLS 1.0 或真实 WebSocket。唯一运行的服务是临时回环测试端点。
探针与脱敏结果在 `tmp/multiplayer-p0-20261206/`，测试密钥不入库。

### P0 WebSocket 分层对照

在同一回环测试设施中增加自有 WebSocket 夹具。客户端发送版本 8 升级请求并验证
`Sec-WebSocket-Accept`，服务端返回 101。随后客户端发送带掩码的二进制订阅 `400`，
服务端发送无掩码的二进制回执 `401`。两次对照均校验了专用测试证书和地址。

| 受控传输 | TShark 与 SDK 实测结果 |
| --- | --- |
| TLS 1.2 | 同一 TCP 流解析出升级和 2 帧，从抓包导出的 6／11 字节应用负载被 SDK 识别为订阅和回执，均逐字节往返；将回执当上行输入返回 `protocol.wrong_direction` |
| TLS 1.0 `0x002F` | TShark 确认 ServerHello 参数与已观察的正版 443 连接一致，随后成功解析版本 8、101 和 2 帧，导出的应用负载同样通过 SDK 往返 |

未提供测试密钥时，两段抓包均无可解析 HTTP 或 WebSocket 行。后一个抓包
`tmp/multiplayer-p0-20261206/ws-tls10.pcapng` 的 SHA-256 为
`8693b0faab65bd1fccc357aa54e5905c92996134665df7e67f4f765fe2417d2e`。
旧 TLS 配置只存在于本回环测试进程。消息内容来自静态契约构造，尚未观察正版 WebSocket
应用帧，也没有验证长帧、分片消息、会话绑定或断线补拉。后续真实样本应沿用同一验证顺序，
先核对流、升级与方向，再把完整应用负载交给 SDK。

### P0 进城读链的两类下载与两类订阅

重新交叉核对旧开发版反编译源码。以下是控制流证据，零售客户端的请求与 WS 帧仍需实测。

| 阶段 | 静态证据 | 对首个服务端夹具的影响 |
| --- | --- | --- |
| 下载分支 | `GB/cManagedGame/DownloadStart.c:29–56` 中，自有城市走 `LoadBox`，自有且 full 模式时传 active；非自有城市走 `LoadBoxState` | 至少记录自有活跃城和非自有城两个案例，仅有 `/state` 实样不能充当已证实的完整加载响应 |
| HTTP 路由 | `anonymous/cDownloadGameTransaction/CreateRequest.c:58–82` 依据 `mbStateFileOnly` 选择 `box/<id>` 或 `box/<id>/state`，active 分支附加 `?active=true` | 分开行记录请求和响应，尤其要补 `box/<id>?active=true` 的媒体类型、正文边界和增量组成 |
| 新区域订阅 | `SC/cGameAppMode/LoadBoxesFromRegionInfo.c:520–522` 用区域 `mRegionBoxID` 排队 `BoxUpdatesRegister`，再结束 group-load 注册。`GB/BoxUpdatesRegister.c:24–39` 注册 `600→601`；`GB/BoxUpdatesUnregister.c:20–33` 注册 `602→603` | 增加区域级订阅取证。应用层排队顺序不能当作网络到达顺序。现有 SDK 对这四个 ID 仍走 `Unknown` |
| 城市增量订阅 | `GB/cManagedGame/OnEndLoad.c:28–46` 在加载成功分支调用 `DeltaStart`；`DeltaStart.c:20–27` 要求 full、owned、未开始 delta，以 `mServerBoxID` 注册 `400→401`。`GB/cGameManager/SwapGameHandling.c:80–87` 还有切换游戏处理路径 | 对自有活跃城市观察 `400`，同时记录加载、切换和重连的触发点。不把它设为只读或非自有城市的通用前置条件 |

共用订阅基类 `anonymous/cNetWebSocketSubscribeBoxTransactionBase/Create.c:21–24`
写消息 ID 和 Box ID，`HandleResponse.c:20–23` 读取 8-bit 与 64-bit 字段。
随后按构造指令中的消息号、回执号和实际虚表地址追踪，证实两组区域事务与两组城市
增量事务共用相同的创建和回执读取槽位：

| PE SHA-256 | 600/601 虚表 | 602/603 虚表 | 共用创建／回执函数 |
| --- | --- | --- | --- |
| 开发版 unwrapped `03045b870a3b3c405af72e0cd21c07aed1dfa9f08c0b8dd12aece4bcbf1f056e` | `0xC5BB9C` | `0xC5BBC0` | `0x5DCD70` / `0x5DCDC0` |
| 离线零售版 `2b0aff527baa3aa536aca6c68332c208d1dbd904695f0f985d17d56b128d48ab` | `0xD1A028` | `0xD1A04C` | `0x5B1D40` / `0x5B1D90` |

两版的创建函数都从事务对象的同一偏移取消息 ID 和 Box ID，回执函数走相同的
读字段槽位。结合开发版的迭代器写入函数，最小应用层向量为 `600/602` 的 2 字节大端
消息号加 4 字节大端 Box ID（6 字节），`601/603` 的 2 字节大端消息号加 1 字节及
8 字节大端字段（11 字节）。回执消费函数未用返回字段驱动明显分支，因此未证实第一个
字段的成功字面值或 8 字节字段的身份含义。占用／权限也不能从 `mOwned` 推出完整规则。

验证脚本为 `tmp/multiplayer-p0-20261206/region_ws_slots.py`。正版安装文件
`4e5f136a7bf58a52c4b97ed9c9a615a118d4a696e13aa8caa6a0a51fd4516d35` 的磁盘代码段未匹配到
同一指令布局，这不构成运行时缺少这些消息的证据。按已验证版本可先构造服务端向量，
正版应用帧仍是生产兼容性验收条件；本轮没有修改 SDK 公开枚举。

### P0 区域订阅模拟服务夹具

用 `tmp/multiplayer-p0-20261206/websocket_loopback.py --tls10 --region` 在回环地址
建立证书通过校验的 TLS 1.0 `0x002F` 会话，完成 WebSocket v8 升级，执行区域订阅、
回执、取消订阅、回执。模拟端按上行 Box ID 修改连接内订阅集合，最后断言该集合为空。
从 TShark 解密抓包提取的应用帧与独立写入的向量逐字节相同：

| 方向 | 消息 | 应用帧十六进制 |
| --- | --- | --- |
| 上行 | 600 | `025812345678` |
| 下行 | 601 | `0259fe0102030405060708` |
| 上行 | 602 | `025a12345678` |
| 下行 | 603 | `025b7f8877665544332211` |

回执使用两组刻意不同的原始值，测试其保存方式。它们不是实测成功值或 Box ID。
现有 SDK 对四条帧都返回 `Unknown`，并可逐字节往返。夹具验证了模拟端状态转移和帧形态，
没有验证正版客户端是否接受这两条回执，也没有验证区域更新通知或重连补拉。
原始回环抓包 `ws-region-tls10.pcapng` 的 SHA-256 为
`791d4b1ed278e20362d556c179ce0824bcb7de03d5bffe2d636e9372839164a1`。

### 正在运行的正式版直测

用户要求直接观察已运行的正式版。以 SimCity PID 32816 当时的实际远端为过滤依据，
在 WLAN 被动采集 65 秒，`18.202.125.145:443` 与 `34.246.92.242:2001` 均有流量。
`tmp/retail-live-20261206/retail-live.pcapng` 共 1,204 包，零抓包器丢包，SHA-256 为
`412c0ffddcb9051154103097986087a2a53b59f36b9094a4b376c7355ec685f1`。采集后 PID
仍有响应，未注入进程、未修改设置、未控制游戏。

- 新建的 `18.202.125.145:443` TCP 流 4 从相对 25.395 秒起，捕获到 TLS 1.0／
  `0x002F` ServerHello。排除 TShark 标记的重传后，上行 TCP payload 为 993,652 字节，
  包括 TLS 开销。约 30.268 秒出现一个服务端 368 字节 TLS 应用记录。
- 既有 2001 流在约 25.381 和 25.619 秒各有一个 32 字节 TLS 应用记录，没有新 TCP 握手。
- 用户随后确认，整个窗口一直在城市内建设，从未切到区域视图。将此窗口标记为城内建设，
  不作为切区域或进城加载样本。没有逐次建设操作的时间戳，不能把某个动作和流 4 建立因果关系。
  大块上行可用于后续对照城内同步或保存，但不能据大小认定为 play delta、快照上传，也不能
  认定后续记录是保存回执。本轮未得到明文，不能用于验证 SDK 的业务载荷解码。

### 正式版明文取证路径

用 TShark 对正式版 1,204 包重新启用 2001 的 TLS 解码，过滤 `http or websocket` 仍为零行。
抓包未附带可用于解密该会话的材料。可见的 TLS 1.0 和套件号是协商元数据，不能直接恢复
HTTP 正文。对旧客户端是否支持 `SSLKEYLOGFILE`，本轮没有找到源码证据，不能直接套用
受控 Python 客户端的成功结果。

旧开发版源码提供了两个比套接字层更接近业务数据的候选点：

| 目标 | 证据位置 | 可验证内容 |
| --- | --- | --- |
| HTTP 方法、状态及正文 | `EA/Internet/HTTPClient/ReadResponseHeaders.c:178–189` 组装响应头；`ReadResponseData.c:70–103` 从客户端 socket 抽象读取并写入响应流；上传由 `WorkerThreadFunction.c:117–149` 处理 | 首个样本只记录脱敏路由、状态码、内容类型、长度和结构，区分上行初始快照与 play delta |
| 完整 WebSocket 应用消息 | `SP/cWebSocketClient/ReceiveData.c:32–41` 在帧解析之前收到字节；`SP/cNetWebSocketManager/HandleReceiveJobFinished.c:35–39` 对处理后的消息先读取 16-bit ID 再分派 | 优先在分派层验证方向、ID 和帧长度。`600–603` 的字段验证可在脱敏或自有夹具上独立完成 |

开发版的 HTTP 和 WebSocket 类都有明文日志函数，但构造分别在 `HTTPClient.c:39`
和 `cWebSocketClient.c:69` 将 `mnLoggingEnabled` 设为零。未在已导出的 C 函数中确认
运行期开关，也未确认正式版保留该日志路径。以前撤回的代理和内存扫描不作为默认采集方法。
下一次实验应先验证正式版是否有受支持的诊断出口。若无，只有确认正式版对应的应用层边界
和参数布局后，才适合做有停止条件的定点观察。本轮没有附加进程或取得正式版明文。

#### 开发版与离线零售版的交接点交叉验证

开发版 `EA/SSL/StreamSSLSocket/Read.c` 和 `Write.c` 确认包裹 `SSL_read` 和 `SSL_write`。
`global/SSLSocketBIORead.c` / `SSLSocketBIOWrite.c` 在另一侧调用普通 socket，属于网络传输
位置。`SP/cWebSocketClient/AllocateSocket.c:32` 在 TLS 分支创建 `StreamSSLSocket`。
因此观察本机业务格式时，可优先找已解密响应或已重组 WS 消息；直接观察普通 socket
仍只能得到加密流，嵌入式 SSL 也不能用已加载的 Windows SSPI 导出证明调用路径。

对前述 SHA-256 为 `03045b…f056e` 的开发版和 `2b0aff…d48ab` 的离线零售版，使用
Capstone 保留指令及非地址操作数，屏蔽调用目标、镜像内地址后，在零售 `.text` 中各有
一处候选。进一步反汇编核对了函数内的调用位置和参数处理：

| 功能 | 开发版 VA | 离线零售版 VA |
| --- | --- | --- |
| `StreamSSLSocket::Read` | `0x90AD10` | `0x95B430` |
| `StreamSSLSocket::Write` | `0x90AD90` | `0x95B4B0` |
| `cNetWebSocketManager::HandleReceiveJobFinished` | `0x44CA80` | `0x4101B0` |

`ReceiveData`、CityBox 下载回调和 delta 上传构造函数未命中同一签名，不能据此认定
这些函数不存在。脚本 `tmp/multiplayer-p0-20261206/plaintext_matches.py` 与输出保留本地。
正在运行的正版安装不是上述已验证 PE，不能套用这些 VA。下一次验收先确认同一构建的
函数边界，再只观察目标事务，记录脱敏路由、类型、长度和字段结构。此次是静态核对，
没有破解 TLS、读取会话密钥、附加游戏或获取新的应用明文。

#### 运行中的正版取得首个可配对的明文事务

PID 32816 的 `SimCity.exe` 加载基址为 `0x400000`、映像大小为 13,033,472 字节。
Toolhelp 模块快照因 Windows 错误 5 拒绝访问。Frida 以三个固定的短读取和入口附近各
64 KiB 的可执行区间匹配指纹，找到移位入口。在对应函数短窗口屏蔽镜像内地址后，运行版
分别与离线参照匹配 40、42、37 条指令：TLS 读 `RVA 0x561450`，TLS 写 `0x5614D0`，
WS 接收分派 `0xFFC0`。直接套用离线版原 RVA 的三个窗口均不匹配。

对 TLS 读写做了两轮定时 Frida 观测。每次安装前比对实际指令窗口散列，结束时卸载钩子
并分离进程。只输出方向、字节数、允许的路由类别和 HTTP 状态。首行可跨短读拼接，原始
请求头、查询串、认证信息、会话密钥和正文均未写盘。第二轮 22 秒内有 518 次正长度
读取和 8 次写入，在同一 socket 别名中观测到 `GET /simcity/box/<id>/state`（分类
`box state`）与 `HTTP 200`。没有读到可报告的 `Content-Type` 或 `Content-Length`，
也没有证实自动保存请求、响应正文结构或实际 WebSocket 帧。观测后同一进程仍有响应。

脚本与脱敏输出位于 `tmp/multiplayer-p0-20261206/`，第二轮结果为
`retail-live-header-fragments.json`。接下来应在已确认路径上识别少量非敏感响应头和正文
结构，区分 `box/<id>` 与 `/state`，并单独对齐保存请求及回执。不要把先前加密流量中的
大上行直接套为这条 GET 的关联事务。

#### 正版拜访往返的 140 秒明文摘要

同一 PID 的定点观察从香港时间 05:57:17.190 开始，持续 140 秒。分片 HTTP 首行和头部
在进程内有界拼接，落盘的只有脱敏摘要。按同一 socket 别名与 HTTP 响应顺序配对得到
62 个完整请求头／响应头事务，另有 1 个未配对请求和 0 个未配对的最终响应。观察结束后
已卸载钩子，进程仍有响应。以下长度为 HTTP `Content-Length`，不含 TLS 开销。

| 请求时间（香港） | 明文方法与路由类别 | 状态／响应长度 |
| --- | --- | --- |
| 05:57:45.313 | `GET /simcity/box/<id>`，没有 `active=true` | 200／791,966 |
| 05:57:45.355 | `GET /simcity/box/<id>/state` | 200／420,695 |
| 05:58:05.085 | `GET /simcity/box/<id>/state` | 200／85,717 |
| 05:58:14.741 | `GET /simcity/box/<id>?active=true` | 200／760,471 |
| 05:58:14.793 | `GET /simcity/box/<id>/state` | 200／420,975 |
| 05:59:32.829 | `GET /simcity/box/<id>/state` | 200／85,997 |

两组完整城市路径和 `/state` 的请求起点分别相差 42 ms、52 ms，属于不同连接。
这次明确看到了零售客户端确实使用完整路径与 active 参数。缺少用户到达视图的精确时间
和脱敏 ID 关联，不能声明两条并行请求下载的是同一座城，也不能仅按时间确定归属。
另有两条未知路由的 PUT，上行 `Content-Length` 分别为 122,097 和 22,204，均获
HTTP 200 和 8 字节回执。未记录可识别的路由模板或正文，暂不认定为保存或 play delta。

落盘文件为 `tmp/multiplayer-p0-20261206/retail-visit-plaintext.jsonl` 与配对摘要
`retail-visit-paired.json`。前者 SHA-256 为
`d28bff932eeb1641b9237bc49241dc7bf70de9550a9a7c0d8b6f8ff4e63d7afc`。
摘要只输出允许列表命中的媒体类型，空值表示未识别。本轮没有保存请求或响应正文，
没有采集 WebSocket 消息字段。

#### 新启动会话的正文摘要验证

用户重新启动正版，PID 34704 的指令散列通过此前 profile 检查。先做 15 秒菜单短测，
正常卸载，无 HTTP 数据。随后运行 140 秒观测器，正文经增量重组后才输出摘要，共 71 条
完整 HTTP 消息。存在 11 个 `duplicate header` 错误方向和 2 个停止时未完成方向，不能
当作完整启动时序。已修正解析器对未使用的重复头过严的问题，保留 framing/media 关键
头的重复拒绝策略，6 项离线测试通过。该修正尚未在正式版新观测中验收。

本轮完整响应确认 224,890、219,141、239,577 字节三个 `application/simcity-box`
正文均有 gzip 签名。还有正文被归类为 opaque 的完整城市路径响应，完整响应不能直接
一律套用 gzip 拆分器。

首次完整记录 `PUT /simcity/box/<value>/delta/session/<value>`，媒体类型为
`application/octet-stream`，正文 5,968 字节，SHA-256 为
`31d1f224078532431b3df41cd49f52269e34787bd5d7b6c4fdbc440ed51983da`。约 479 ms 后同一
socket 别名收到 HTTP 200 和 8 字节正文，SHA-256 为
`e6641a4bc2e013c378c04225a5d889ad9c080a1faa2e69e775e0703ff5bfdef1`。未保存原始正文或 ID，
尚未解释该 session 标识及回执值，不能把它与此前 tick 路由等同。

输出 `tmp/retail-http-session-20261206/own-city-entry.jsonl` 的 SHA-256 为
`3f1dfe318d1708bd7a95fcb58d80b9a8696dae378a255c8236efcf22c1d9817b`。
观察器已自动卸载并分离，游戏仍有响应。仍缺实际 UI 到达时间点及可交给 SDK 的正文样本。

#### Session 上传回执的文本编码

同一正式版 PID 34704 再做 50 秒定时观测。重复的未使用头部修正后，本窗口输出 12 条
完整 HTTP 消息，零 framing error，停止时两个方向未完成。正常卸载后游戏仍响应。

`PUT /simcity/box/<value>/delta/session/<value>` 上传完整的 258,823 字节
`application/octet-stream` 正文，约 279 ms 后配对 HTTP 200 和 8 字节回执。
回执散列仍为 `e6641a4bc2e013c378c04225a5d889ad9c080a1faa2e69e775e0703ff5bfdef1`，
与上一轮 5,968 字节上传的回执相同。受限整数观察转回字节后验证 8 字节全部是 ASCII
十进制数字。因此该样本支持十进制文本解释，不能把它作为两个二进制整数的既定契约。
数字的身份含义尚未确定，两次正文长度不同但回执相同，不支持“回执是上传字节数”的解释。
旧开发版 `cUploadDataTransaction/HandleResult__2.c:22–25` 只判断传输结果，未消费正文，
需继续找保存状态机的其它消费者。

观察器只为已配对的 session PUT 回执输出整数视图，其它响应不输出该字段。连接别名按
对象地址分配，跨事务复用仍需保留生命周期限制。记录文件
`tmp/retail-http-session-20261206/session-ack-check.jsonl` 的 SHA-256 为
`a4d48a705de1b5b7e0f81d8877b1b9855efd45cfe0e6bbbb29d8ef6891a61d1a`。

#### 用户标记的拜访与回城明文窗口

同一 PID 34704 观测 150 秒，用户分别确认已到拜访城市和已回城，收到确认的香港时间为
11:58:19 和 11:59:28（确认时间不是加载完成的精确时间）。得到 122 条完整 HTTP 消息，
零解析错误，停止时两个方向未完成。定时卸载后游戏仍响应。

| 香港时间 | 请求及配对结果 |
| --- | --- |
| 11:57:37 | `GET box/<id>/serverdelta/<id>` → 200，`application/octet-stream`，172 字节，增量起始标记 |
| 11:57:39–44 | 不带 active 的完整城市 GET → 200，626,340 字节；并行 `/state` → 200，421,815 字节 |
| 11:57:46 | `PUT box/<id>/exit`，空正文 → 200，空正文 |
| 11:57:47 | `PUT box/<id>/delta/session/<id>`，2,411 字节 → 200，8 字节 ASCII 十进制正文 |
| 11:58:31–11:59:01 | 带 `active=true` 的完整城市 GET → 200，626,342 字节；并行 `/state` → 200，422,095 字节 |
| 11:59:03–04 | `PUT box/<id>/exit`，空正文 → 403，空正文 |
| 11:59:04–11 | 五次 `GET box/<id>/serverdelta/<id>` → 均 200，正文分别 88、136、172、112、136 字节，均为已知增量起始标记 |

`box/<id>/serverdelta/<id>` 和 `exit` 从静态候选提升为已观察路由。完整城市响应本轮
仍是 opaque 签名，不能假设为单一 gzip。403 的权限或占用原因尚未验证。没有原始 ID
关联，不能将 exit 的两种结果直接映射到自有／他人城市。HTTP 事件是正文结束后记录，
跨连接完成顺序不代表客户端发起顺序。观察器也未读取 WebSocket 字段。

文件为 `tmp/retail-http-session-20261206/visit-return-complete.jsonl`，SHA-256 为
`82b6890b6626632845404d874d27c86194221e261f9d3b0a731132a04d3c7e7e`，确认时间保存于
同目录 `visit-return-markers.jsonl`。下一份模拟端夹具应包含 session PUT、文本回执、
增量下载以及 exit 成功／拒绝，之后用原始负载和身份关联确定生成与权限规则。

#### Play-log 封装与上传确认的静态约束

旧开发版 `GB/cEcoGame/LogStart.c:55–100` 先写 16 字节 `A5`，在该位置之后可选 gzip，
内部依次写 u32 版本（该构建为24）、脚本 ID、脚本版本、模拟 tick、add-on 数量、
ID 数组及版本数组。`LogFinish.c:55–76` 先结束压缩流，再往原始流写 16 字节 `5A`。
因此上传体即使不是以 gzip 开头，也可能带压缩日志，不能整体交给 gzip 解码器。
`SP/DecompressStream.c` 仅在当前流位置有 gzip 签名时解压，否则按原始流处理。

`ApplyDeltaToStateInternal.c:209–250` 校验起始标记，读版本11–24与头部，版本大于16
时读取两组 add-on 数组。`DecodeActionHeader.c` 要求最高两位为1，action ID 是高字节
低6位且小于47，data1/data2各有内联值、-1哨兵及后续大端i32扩展。动作没有统一长度，
必须按 action 和版本消费字段，不能跳过未知动作后继续猜边界。其 server-delta 动作在
此构建读32位 stamp，不能套到已观察含64位 stamp 的零售v4增量。

旧上传路径 `cDeltaManager/cDeltaUploadTask/Process.c` 状态8计算MD5、状态9调用
`AddBoxDelta`，成功通知后写本地chunk状态，`DeltaUploadFinished.c` 还要求 UID、deltaId
及当前任务状态均匹配。`cUploadDataTransaction/HandleResult__2.c` 没有消费正文。这条
静态链不能解释正式版 `delta/session` 的数字回执，仍需定位同构建消费者。

观察器已加 play-log 首尾标记识别，5项解析器测试和3项适配器测试通过。正式版40秒短测
未发生session上传，只读到两条完整HTTP消息，停止时两个方向不完整。已卸载且游戏正常，
本轮没有获得新的play-log格式实证。输出文件为
`tmp/retail-http-session-20261206/playlog-marker-check.jsonl`，SHA-256为
`83fcb9f3d28268aea0b3beb0942e99f1b4f7711617eaea59afd035f27f88cbe5`。

#### 正式版自然上传验证 play-log 外层

在同一 PID 再观测150秒，捕获 `PUT box/<id>/delta/session/<id>` 的完整3,009,681字节
正文。观察器验证前16字节全为 `A5`、末16字节全为 `5A`，与旧版日志封装证据对应。
正文 SHA-256 为 `b52d0180b459c0c91ca40d1c5bf16302f65c783c9dcacc4993f033fe4476430e`。
配对 HTTP 200 和8字节ASCII数字回执，散列仍为 `e6641a4b…bfdef1`。本轮共18条完整HTTP
消息，无解析错误，两个方向在定时停止时未完成。已卸载，游戏仍正常响应。原始正文未落盘，
尚未证实标记之间的压缩形式、日志版本、动作字段和stamp宽度。

SDK 新增 `openscp_sdk::protocol::playlog::split_envelope(bytes, max_bytes)`，只校验大小及
完整外层标记，返回借用的 `encoded_log`。不解压、不扫描或跳过动作、不改写原始负载。
协议测试覆盖借用、大小、短输入、损坏标记和尾部额外字节，SDK protocol 特性测试也通过。
SDK测试使用独立构造向量，真实上传只通过观察器验证首尾与长度，不能声称已用SDK解析全部上传。

摘要 `tmp/retail-http-session-20261206/natural-upload-markers.jsonl` 的 SHA-256 为
`9c5d1697a7eda71a29131fbbb564e88f8de75af81e895c5087e3d8d7b95122aa`。

#### 正式版 play-log 的内层版本为29

下一轮对同一PID定时观测120秒。完整 session 上传正文2,365,206字节，SHA-256 为
`ccf22c2071013bb0acb39d577a69b144577458d04c998d3a6b7f5fe22e6aa8b8`。
首尾A5/5A正确，起始标记后有gzip签名。仅用最多256字节原始前缀，限制解压输出为4字节，
按大端读取到版本29。本探针没有解压整个日志或验证gzip CRC，摘要明确标记
`inner_validated=false`。不能将此结果描述为已验证全部日志内容。

此结果直接限制旧源码的使用范围：`ApplyDeltaToStateInternal` 的旧11–24版本校验和动作
消费只可作对照，不能用来重放正式版29。SDK可以继续保留外层原始字节，内层需要独立的
v29版本分派和字段证据。下一步应在同构建确认头部消费及与server-delta stamp的关联，
再扩展SDK的有界读取器。该窗口观察器已卸载，游戏仍正常响应。

离线测试覆盖raw/gzip头探测、跨块输入和限量前缀，现共9项解析器与适配器测试通过。
实际输出在 `tmp/retail-http-session-20261206/playlog-version-check.jsonl`。

#### v29 写入头定位与读取器开发中

旧函数入口签名未匹配时，改用A5四次写入常量确定离线零售版日志写入块。在已核验
`2b0aff…d48ab` 的PE，`0x5D4656–0x5D4695` 连续写入四个A5 u32；
`0x5D46BE–0x5D46CE` 进入可选压缩；`0x5D4717` 明确压入29，经同一写函数输出。
接下来相同写函数按顺序接收脚本对象vtable槽 `+0x10`、`+0x14` 的返回值，以及模拟tick。
随后槽 `+0x18` 提供count，`+0x1C` 与 `+0x20` 提供两组u32数组。与开发版有名称的
写入代码交叉对照，这对应脚本ID、脚本版本、tick、add-on count、ID和版本数组。

已开发 `playlog::read_v29_header`，只读解压后的头部并保留动作原字节，检查版本29、
数组大小上限、乘法边界和截断，未知版本明确拒绝。独立向量验证两组数组、尾部借用和
所有短输入边界。尚未取得零售版完整解压头交叉核验，动作语义和真正游戏恢复仍待完成。
遵从用户要求，此阶段累计修改保留工作区，待形成较完整成果后集中提交。

本轮已取得真实头交叉验证：同一正式版PID 34704的120秒观测窗口中，完整上传596,658字节
session正文，A5/gzip/5A正确，版本29、18个add-on。观察器仅导出164字节固定头及两组
数组，动作未导出。Rust `playlog_header_check` 直接读取这些真实字节调用 SDK，确认
18个ID与版本数组的边界、全部短输入拒绝和调用方数量上限，输出PASS。

离线零售版消费端 `0x5EDCDE–0x5EDCEE` 的减24再与5比较，确认读取版本范围24–29；
后续 `0x5EDD29–0x5EDDB2` 读取数量及两组数组，与已定位writer顺序一致。
头部的运行期采样、零售writer/reader和SDK三方面现已交叉核对。动作区尚未解析，
全流CRC和真实重放仍待完成，不能将头通过当作城市恢复通过。

本窗口输出180条完整HTTP消息，停止时2个方向未完成，无framing error。已自动卸载，
游戏响应正常。原始压缩前缀仅限4096字节，解压输出也限4096字节；只把完整v29头导出到
`tmp/retail-http-session-20261206/v29-header-check.jsonl`。改动仍累计保留工作区。

动作头新增零售版证据。离线零售PE `0x5CC1D0` 校验最高两位和ID<47，data1继续使用
65534扩展／65535为-1。`0x5CC24B–0x5CC26A` 比较传入日志版本与27：旧版data2的
62/63阈值从27起改为254/255。因此v29的62和63都是普通内联值。唯一静态直接调用点
`0x5EE3A6` 从日志版本变量传入该值，随后按动作ID进入跳转表。

旧开发版 `UpdateServerDeltas` 的编码调用把 ApplyServerDelta 标为25。零售分派表
`0x5F0778` 的25号入口是 `0x5EF4B9`，版本小于25时读取u32，版本>=25时调用不同的
8字节读取函数，随后分别比较pending delta的两个32位字段。结合原来零售v4 stamp
超过u32的样本，v29引用必须保留64位。版本分支及比较在 `0x5EF4B9–0x5EF538` 可复核。

SDK已补v29动作头与已定位ID25引用的读取，包含254/255扩展、-1、负扩展值、非法ID、
截断和超过u32的stamp测试。均通过。引用读取器不定位边界，不扫描正文，不能据此声称
所有动作或城市恢复已实现。这两项格式仍缺从真实动作流取得的直接样本，暂按静态证据
开发并保留未提交修改。

本轮120秒观测取得16,801字节真实session上传，v29、18个add-on，首动作头为ID23、
4字节。只导出该动作头，未包含动作载荷。`playlog_header_check` 直接调用SDK读取
真实头并验证消费4字节、所有短输入拒绝，PASS。该样本未触发254/255扩展，扩展路径
仍由独立构造向量验证，不能声称已覆盖真实扩展头或动作25。

离线零售跳转表的23号入口为 `0x5EFAD9`，检查单位和事件槽，再为事件规则附加状态，
与旧开发版 `kLogActionEventRuleAttach` 的控制流对应。零售版把事件槽数量更新为22，
并在版本<26且槽号>10时调整槽号。到 `0x5EFBF4` 汇合前未发现直接读取流的调用，
但继续遍历前仍需审查相关调用的副作用，不能未经核验就按固定长度跳过所有同名动作。

新输出 `tmp/retail-http-session-20261206/v29-action-check.jsonl`，观察结束已分离进程，
游戏响应正常。未解析全部日志，也未做保存恢复，工作区修改继续累计。

后续实现有上限的已知动作前缀读取。ID23分支调用的零售 `0x61D8A0–0x61D9A9` 与
开发版 `cEcoUnit::AddStateForRule` 对应，只操作规则索引和状态集合，未接收日志流。
ID0直接累加tick。ID25有额外8字节stamp。这三个分支先加入安全前缀读取。

新120秒正式观测取得685,228字节上传，首动作ID34，初始SDK在偏移0明确停止。随后核对
零售分派34号入口 `0x5EFBF9–0x5EFCAC`：检查单位及sink槽，查规则，再调用同一个
AddStateForRule，之后汇合到下一动作，不读额外日志字节。由此加入ID34无额外载荷支持。
同一真实4字节动作头通过SDK读取，消费4字节；先前真实ID23也通过单动作前缀检查。
这是两段已定位真实动作头的验证，不是全部动作流遍历验收。

窗口输出172条完整HTTP消息，无解析错误，停止时两个方向未完成，定时卸载后游戏响应。
观察器只导出有界的已知动作前缀与首个未知动作头，未知载荷不导出。当前SDK对0/23/25/34
提供连续读取，在其它ID前停止；动作限额和截断路径有独立向量测试。源码测试已通过，
下一步仍需扩大已知前缀的真实覆盖，确认后续动作与完整server-delta依赖。

单位规则扩展的静态核对：ID1分支 `0x5EE3EB–0x5EE4C3` 在v28后采用当前单位，
然后调用 `0x5CE680`。该函数读取三个i32，调用 `0x5CD240` 读取u32数量及对应ID数组，
与开发版 `anonymous/ReadRuleState.c`、`GB/DecodeIDList.c` 一致。SDK新增带数量上限的
借用式规则状态读取。ID2分支 `0x5EE4C8–0x5EE505` 在v28后设置当前单位，不读附加载荷；
ID3分支 `0x5EE50A–0x5EE605` 额外读一个i32状态索引。前缀读取加入1/2/3，仍不模拟状态。
向量测试验证三个动作连续经过后停在未知动作4，包括选中ID数组、负数和截断路径。

新120秒真实观测捕获1,148,651字节session上传，v29、18个add-on，首动作34、下一动作28。
导出经验证的已知前缀和未知28的头，Rust SDK消费4字节并停在28前，PASS。本样本没有走过
新增ID1/2/3，不能代替这些分支的真实运行期覆盖。输出位于
`tmp/retail-http-session-20261206/v29-rule-prefix-check.jsonl`，观察器结束后已分离且游戏响应。
新增有界预览导出支持在输入预览耗尽时标记 `bounded_preview`，避免把预览尾当成完整日志结尾。

### v29 交易投递动作与本轮观测边界

零售分派表 ID28 入口 `0x5EF800` 先验证 header data1 对应的交易槽，
在 `0x5EF81F`、`0x5EF87A` 两次调用 ReadInt32（`0x8EB660`），分别读取
目标单位槽和 sink 索引，然后调用 `0x5D3F60`。这与开发版
`GB/cEcoGame/ApplyDeltaToStateInternal.c:1616–1637` 的
`kLogActionDeliverTransaction` 对应。SDK 新增 `read_v29_delivery_target`，
前缀读取支持28的附加8字节；字段保留有符号值，语义有效性由模拟状态判断。
未知动作仍停止，未提供交易执行或日志重放。

真实旧样本只有28头、没有目标载荷。检查器将其作为历史停止边界独立验证，
不补造字节、不声称已完整解码28。新观察器记录未知停止头的长度，
Python向量验证完整目标消费及所有载荷截断；Rust向量验证扩展动作头、字段、
下一动作边界与截断。sc-protocol 全部13条单测及1条doc-test通过，HTTP相关
Python测试14条通过；旧真实样本通过SDK历史边界核对。

本轮正式版PID34704被动观察120秒，记录186条完整HTTP消息，解析失败0，
结束时两个方向未完成；已记录stopped、detached、finished，游戏仍响应。
窗口内没有session上传，不能作为ID28完整载荷的真实验收。
输出 `tmp/retail-http-session-20261206/v29-delivery-prefix-check.jsonl`，SHA-256
`625f6475c5d0f5d79623c4bec04fd9d02339bb9c877bb565772e864454f90abc`。
下一步取得新session上传并跨过28定位下一未知动作，然后继续核对server-delta依赖；
当前仍不能声称具备第三方模拟服务端的完整执行能力。修改继续累计，不做零碎提交。

### SDK阶段成果：真实动作前缀与v4增量子集

新180秒观察捕获1,322,196字节session上传，SDK读取v29头、18个add-on，连续
消费导出的680字节、64个动作：ID1共17、ID2共9、ID3共20、ID28共9、ID34共9。
首个投递目标为 transactionSlot=165、unitSlot=271、sinkIndex=1。
这首次覆盖真实ID1/2/3/28载荷，之前仅构造向量覆盖的限制在本样本范围内解除。
64是观察器的动作导出上限；本轮停在该上限，不是找到整段日志结尾，也没有验证
整个gzip CRC或执行交易。SDK按单动作再次遍历，消费量与整段前缀一致。

观察器输出 `tmp/server-delta-20261206/delivery-live-01.jsonl`，SHA-256
`867c8b56b9ea07a369e4a8fae61eba107eb299293e1fba48dc4545c54bfdaaa9`。
窗口264条完整HTTP，解析失败0，结束两个方向未完成，stopped/detached/finished均记录，
PID34704仍响应；不操作游戏、不修改网络路由。

公共SDK新增 `protocol::server_delta`，将已验证Python探针的v4子集迁为显式受限编解码：
u64 stamp、kind9/flags8000的标量属性、空messages/packages、两类add-on数组与双端标记。
读取借用原字节，字段顺序及标量位模式不变；每块字节与每数组数量分别受限。
未知版本、属性类型/flags、非空messages/packages明确拒绝；不自动降级或跳过未知结构。
编码重新验证输入数组及上限，不把解析成功当作服务端业务合法性或stamp有效性验证。

`server_delta_check` 通过 `openscp_sdk::protocol` 读取既有真实216,881字节CityBox响应：
11个块、2,860字节尾部逐块重编码完全一致，拼回原gzip后的完整HTTP正文逐字节一致。
原响应和尾部SHA-256与本文开头证据表一致。本机命令：

```powershell
cargo run -p probes --example server_delta_check -- tmp/multiplayer-research-samples-20261206/city-state-response.bin
cargo run -p probes --example playlog_header_check -- tmp/server-delta-20261206/delivery-live-01.jsonl
```

检查通过：sc-protocol全部16条单测、1条doc-test，HTTP相关Python14条，
SDK仅启用protocol的构建检查，以及上面两条真实样本检查。新单测覆盖所有截断点、
64位stamp、跨块边界、借用数据、数组/字节限额、未知格式和修改后输入的编码拒绝。
这构成SDK编解码阶段成果，仍未验证模拟重放、跨城业务或私服进城。
下一步优先补非空server-delta载荷与playlog完整动作覆盖，随后验证stamp匹配和回放。

### 正式版区域切换与拜访观察窗口（历史详细记录）

用户计划在区域与自己城市之间切换并拜访另一城市。对既有 PID 32816 被动观察 150 秒，
抓包每帧截取前 96 字节，仅分析时间、方向和 TCP 长度。抓包器记录 3,204 包，零丢包；
进程结束采集后仍响应。`tmp/retail-region-visit-20261206/region-visit.pcapng` 的 SHA-256
为 `817472280b06eb28fd31250ebd7bbd812cb601f898799bc6c585441992bc4a20`。

`18.202.125.145:443` 有 67 条流，其中 65 条见到客户端 SYN，TCP payload 合计上行
1,351,816 字节、下行 2,570,986 字节。`34.246.92.242:2001` 仍为同一条长连接，未见新 SYN。
字节数排除 TShark 标记为重传的段，包括 TLS 开销。香港本地时间的主要片段如下：

| 时间 | 流 | 观察 |
| --- | --- | --- |
| 05:39:33–05:39:49 | 2 | 上行 964,216 字节 |
| 05:40:15–05:40:21 | 14、15 | 合计下行 960,537 字节 |
| 05:40:21–05:40:25 | 19 | 上行 314,089 字节 |
| 05:41:31–05:41:37 | 56、57 | 合计下行 1,007,949 字节 |

用户随后确认，本轮完成了「自己的城市 → 拜访他人的城市 → 回到自己的城市」。按操作
顺序，05:40:15 的下行是拜访加载候选，05:41:31 的下行是返回自己城市的候选。两个候选
均表现为两条并行的 443 下载流，2001 连接贯穿观察窗口。没有各阶段的独立时间标记，不能
排除后台请求或把某条流确认为某城的存档。逐流 UTC 数据见同目录 `flows.json`。
