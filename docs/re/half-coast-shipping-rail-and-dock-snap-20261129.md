# 半海湾 R2 海运航道、码头捕捉与铁路接入逆向复核（2026-11-29）

本文针对 [half-coast-map-handoff-20261129.md](half-coast-map-handoff-20261129.md) 中 R1 东岸实测暴露的“水边放置码头提示必须放置在捕捉点上”“`F2C46AA3` 已有 63 条 parcel 仍无捕捉点”“`04F90CCD` 水路与 `7B7A0394` 铁路职责待确认”及城市卡 `rail/shipping` 标记问题，给出基于 `SimCity.exe` 机器码与原版三一岬东岸（`08068AED:DACB5A49:031BDB87`，site `1026`）的完整证据链与 R2 落盘参数建议。

配套离线复核探针与自测：
- [half_coast_shipping_rail_snap_audit.py](../../probes/runtime/half_coast_shipping_rail_snap_audit.py)
- [test_half_coast_shipping_rail_snap_audit.py](../../probes/runtime/test_half_coast_shipping_rail_snap_audit.py)

---

## 一、R1 东岸“63 条 parcel 却 0 个码头捕捉点”的精确淘汰位置

渡轮码头（`0xC6C4E7D7`）与贸易港货船船坞（`0xE0D7286F`）均设置 `0x0DB8ACB9 = true`（`InPathSnap`，在 `0x007A0354` 置位 `[esi] |= 0x20`）。鼠标预览时，放置工具按以下三级流水线求取候选点，R1 东岸在**第 2 级**被淘汰为 0 候选：

| 阶段 | `SimCity.exe` 地址 | 实际执行逻辑 | R1 东岸（仅 `0xF2C46AA3` @ `X=-220`）结果 |
| --- | --- | --- | --- |
| 1. 工具路径掩码与搜索半径 | `0x007A14B5`、`0x007A66EE`、`0x007A98B6` | `cToolPlop::cPropData` 初始化 256 位路径掩码 `[0x00FE9C1C..0x00FE9C3B]` 为全 `1`（`0xFFFFFFFF × 8`）；仅当单位模拟包声明 `0x0D2E72D9` 时才调用 `0x005CC560` 收窄。`0xC6C4E7D7` 与 `0xE0D7286F` 均未声明 `0x0D2E72D9`，路径掩码保持全通。`0x007A98B6` 传入 `maxSnapDist = bboxDiag`、`searchRadius = bboxDiag + [0x00D2921C]`（常量 `60.0m`：渡轮码头搜索半径 `149.44m`，货船船坞 `232.33m`）。 | 当鼠标移至 `X=-220` 航道附近时，通过阶段 1；但若鼠标停在 `X=0` 岸边，与 `X=-220` 距离 `220m > 149.44m` 亦超出渡轮码头搜索半径 |
| **2. `GetInPathSnapPoints` 遍历 `ZoningLot`** | **`0x007A5270`（循环 `0x007A5471..0x007A551D`）** | **不遍历 `cParcel` 数组（`[ZoningLotMgr + 0x908]`，步长 `0x88`），只遍历 `ZoningLot` 数组（`[ZoningLotMgr + 0xE8]`，步长 `0x108`）**，核对 `lot.path_slot`、`stamp` 与有效参数区间 `[t_start, t_end]`。 | **`0xF2C46AA3` 生成的 `ZoningLot` 数量恒为 `0`，候选列表为空，直接触发 UI 拒绝提示“必须放置在捕捉点上”** |
| 3. `FilterSnapPoints` 与附属校验 | `0x007A58A1`、`0x007AFD30`、`0x007B0143` | 校验路径端点净空 `0x0DC08E55 = 60.0m`（`0x007A58A1`）、`GetWorldBounds` 城界（`0x007B021E`）及模块宿主距离 `0x0C8EE92F`（`0x007B0143`）。 | 未进入阶段 3 |

### 为什么 `0xF2C46AA3` 有 63 条 `cParcel` 却生成 0 个 `ZoningLot`，而 `0x04F90CCD` 能生成捕捉点？

在 `cZoningLotManager::UpdateParcelsAndLots`（`0x006F5318..0x006F5354`）中，`cParcel` 与 `ZoningLot` 由**两个彼此独立的路径属性**控制：
1. `0x0BD81A2D` 控制 `cParcel` 生成；
2. **`0x0D6498E8` 控制 `ZoningLot` 生成**：`0x006F5318` 压入类别哈希 **`0xB0861DD7`** 调用 `0x005CC560` 构造禁止生成 `ZoningLot` 的路径掩码，并在 `0x006F5347..0x006F5354` 测试当前路径；若命中 `0xB0861DD7`，`jne 0x006F53DA` **直接跳过 `0x006F4D30`（两侧 `±1.0f` 的 `ZoningLot` 构造）**。

对比两条原版水路属性包（`00B1B104:48E0C800:*`）：

| 水路类型 ID | 原版角色 | `0x0BD81A2D`（`cParcel` 表） | `0x0D6498E8`（`ZoningLot` 类别表） | `0x0DB613DD` 深度 | `0x006F5354` 结果 | 水上寻路掩码 `0x007C9B6B` |
| --- | --- | --- | --- | --- | --- | --- |
| `0xF2C46AA3` | 城外远海区域主航道 | `[0x6AFE622F]` | `[0x1A0E13A2, 0x69E76B61, 0xB0861DD7, 0x27C9C416]`（**含 `0xB0861DD7`**） | `200.0m` | 生成 `cParcel`，**跳过 `ZoningLot`（0 个捕捉点）** | 置位（`0x1A0E13A2`） |
| **`0x04F90CCD`** | **城内近岸码头捕捉航道** | `[]`（空） | **`[0x158D2A2B, 0x69E76B61]`（不含 `0xB0861DD7`）** | `80.0m` | **进入 `0x006F4D30` 生成 `ZoningLot`（提供码头捕捉点）** | **同样置位（`0x158D2A2B`）** |

同时，`cWaterNavigation::InitPathMask`（`0x007C9B6B..0x007C9B89`）将 `0x158D2A2B` 与 `0x1A0E13A2` 的路径掩码按位或写入 `[esi + 0x22C8..0x22E4]`。因此船只可在城内近岸 `0x04F90CCD`（负责码头吸附）与城外 `0xF2C46AA3`（负责连接 `Boat Portal` `0xB9426ECA`）之间无缝寻路。

> **属性语义勘误（更正此前推论）**：`0x0C8EE89B = true`（`[esi] |= 0x200`）与 `0x0C8EE92F` 并非“岸线吸附 / 探水距离”。`0x007B0143..0x007B0181` 的反汇编证明，该分支计算的是候选点与**父级宿主建筑 `[ebp + 0x54..0x58]`** 的二维欧氏距离平方，超出 `0x0C8EE92F²` 时置错误位 `err |= 0x40`（贸易港货船船坞距贸易港本体 `≤ 600.0m`；游轮码头距渡轮码头本体 `≤ 72.0m`）。

---

## 二、四类水运与铁路设施的完整放置合同对照

以下参数均直接取自原版 `00B1B104:40E0C000:*` 与 `00B1B104:40E1C000:*`，可由探针自动核验：

| 设施 | Instance ID | 捕捉模式 | 占地 `lotSize` / `lotOffset` | 端点净空 `0x0DC08E55` | 父宿主距离门限 `0x0C8EE92F` | 关键放置与连接要求 |
| --- | --- | --- | --- | --- | --- | --- |
| 渡轮码头（Ferry Terminal） | `0xC6C4E7D7` | `InPathSnap`（`0x0DB8ACB9 = true`），吸附在 `0x04F90CCD` 生成的 `ZoningLot` 上 | `(96, 96)` / `(0, -56)` | `60.0m` | 无（独立建筑） | 航道中心距岸线 `X=0` 宜为 **`56m..80m`**，使陆侧正面落在 `X ≥ 0` 干地可接城市道路，水侧栈桥深入水面；自身暴露 3 个 `'module_dock'` 槽供游轮码头挂载 |
| 贸易港货船船坞（Cargo Ship Dock） | `0xE0D7286F` | `InPathSnap`（`0x0DB8ACB9 = true`），同样吸附在 **`0x04F90CCD`** 的 `ZoningLot` 上 | `(80, 220)` / `(8, 0)` | `60.0m` | **`600.0m`**（父宿主：贸易港 `0x5EB0017E`） | 属于贸易港附属模块（`0x0CAFBDC3 = [0x5EB0017E]`）：须先在陆上 `600m` 范围内放置贸易港，再将船坞吸附到近岸 `0x04F90CCD` 航道 |
| 游轮码头（Cruise Ship Dock） | `0x31A5448E` | **`ModuleSnap`（`0x0C899F2F = true`，`0x007A8C20`）**，**不吸附任何水路 `EcoPath`** | `(32, 8)` / `(0, 0)` | 无 | **`71.998596m`**（父宿主：渡轮码头 `0xC6C4E7D7`） | 仅能吸附在已放置的渡轮码头 `'module_dock'` 模块点上（4 个候选插槽 `0x0A14EDB3`），不能直接往海岸或航道空放 |
| 客运火车站（Passenger Train Station） | `0x8357B87F` | `RoadsideSnap`（`0x0C899F26 = true`，回退默认路侧吸附 `0x0079F558`） | `(96, 96)` / `(0, 17.5)` | 无 | 无（独立建筑） | `0x0E93DE7A/B = true`（须完全位于干地），正面吸附普通城市道路，背面自带嵌入式站台轨道（`0x0CC8FE7A` `0x012F4CE1`），由玩家拉出 `0x7B7A0394` 铁轨接入区域铁路线 |

---

## 三、原版三一岬东岸（`031BDB87`，site `1026`）水路与铁路基线对照

原版 `SimCityDataEP1.package` 中三一岬东岸初始快照 `08068AED:DACB5A49:031BDB87`（环境 `0xC8156BE2`）同时预置了**近岸捕捉水路 + 远海区域水路 + 区域铁路 + 对应 Portal 单位**：

1. **双水路分层结构**：
   - `path slot 5`（**`0x04F90CCD` 近岸捕捉水路**，7 个顶点）：贯穿城内海岸近水区 `X = +157.0 .. +884.9, Y = -1072.0 .. +1111.8, Z = -863.0 .. -856.4`，专门生成 `ZoningLot` 供渡轮码头与贸易港货船船坞吸附；
   - `path slot 4`（**`0xF2C46AA3` 远海主航道**，2 个顶点）：位于城外 `X = +1156.4 .. +1235.5, Y = -1093.8 .. +1127.0, Z = -863.0`，延伸衔接至 `unit slot 18` **`Boat Portal`（`0xB9426ECA`）** `(961.08, 3417.65, -863.0)`（双向连接 `slot 15` `Trading_City_Connection` `0x4109A3CD`）。
2. **区域铁路干线与双 `Rail Portal`**：
   - `path slot 6`（**`0x7B7A0394` 双线铁路 Train Tracks**）：从城界内侧 `(-1003.13, -718.13, -844.54)` 穿入城市边缘并延伸至区域铁路网，经区域铁路路径连通 `unit slot 17` `(-1217.58, 3926.13, -856.60)` 与 `unit slot 22` `(3558.77, -1481.14, -851.96)` 两个 **`Rail Portal`（`0xA30B4F58`）**（均挂接在 `slot 15` `0x4109A3CD` 上）。

---

## 四、半海湾 R2 具体修改清单（`bootstrap.rs` / `retail.rs`）

1. **在 `crates/sc-properties/src/region_authoring/bootstrap.rs` 中补齐近岸捕捉水路 `0x04F90CCD` 与连接拓扑**：
   - **近岸捕捉航道（`0x04F90CCD`）**：沿 `X = 0` 海岸西侧近水区写入一条南北向 `0x04F90CCD` 航道，推荐 **`X = -64.0`**（满足：与 `X = 0` 陆侧岸线距离 `64m`，适配渡轮码头 `lotSize 96 / lotOffset -56` 的水陆跨骑几何；水深充足；且在岸边鼠标 `149.44m` 搜索半径内），`Y = -3900.0 .. +3900.0`（两端留足 `> 60.0m` 的 `0x0DC08E55` 端点净空），高度 `Z` 对齐海平面（如 `-863.0` 或半海湾实际水面高程）；
   - **远海区域航道（`0xF2C46AA3`）与水上汇合段**：保留外海 `0xF2C46AA3` 主航道，并添加 `0x04F90CCD` 支线或端点相接段使其与 `0xF2C46AA3` 及 `Boat Portal`（`0xB9426ECA`，双向连接 `Trading_City_Connection` `0x4109A3CD`）连通；
   - **预置区域铁路干线（`0x7B7A0394`）**：在东侧陆地（如沿 `X = +2120.0` 高速东侧平行走廊或南北边界）写入一条 `0x7B7A0394` 铁路路径，一端或两端落在 `Rail Portal`（`0xA30B4F58` ↔ `0x4109A3CD`）处，使玩家铺设铁轨即可接入区域客货列车网。
2. **在 `crates/sc-properties/src/region_authoring/retail.rs` 中同步城市卡 UI 标记**：
   - `coastal_ui_registries`（约 `retail.rs:487`，写 `0x67771F5C:0x40464200:0x696447EA` 与 `0x7CCC548C`）目前硬编码 `rail:"false",shipping:"false"`。该 JSON 仅控制地区视图与城市卡图标显示，不参与 `cToolPlop` 放置判定；在 R2 写齐上述水路与铁路后，同步改为 `rail:"true",shipping:"true"`。
3. **新城 vs 旧存档边界与 8192m 运行时注意项**：
   - `.egb` 尾部仅持久化 `ZoneMgr`、`GlobalBins` 与 `History`；`ZoningLotMgr` 在每次读档时由引擎根据 `EcoPathSet` 实时重建 `cParcel` 与 `ZoningLot`。但初始 `EcoPathSet` 与 Portal 单位来自新城模板 `08068AED`，已有旧存档不会自动获得新路径，**R2 需开新地区/新城市验收**；
   - 运行时 `cZoningLotManager` 插入空间索引（`0x006DC9B3`、`0x0085FE2A`）与 `FilterSnapPoints` 城界检查（`0x007B021E`）均调用 `GetWorldBounds`（`0x07E0AC05`），须保持 8192m 城界修正开启，否则 `±1024m` 外的 `0x04F90CCD` 段不会进入空间索引。

---

## 五、复跑命令

从仓库根目录运行：

```powershell
# 1. 运行海运/码头捕捉/铁路探针单元测试
python -B -m unittest probes/runtime/test_half_coast_shipping_rail_snap_audit.py

# 2. 对本地游戏目录与 SimCity.exe 镜像执行完整复核并输出 JSON 报告
python -B -m probes.runtime.half_coast_shipping_rail_snap_audit `
  --game-root "D:\OriginGames\SimCity" `
  --exe "path\to\SimCity_or_unpacked_dump.bin" `
  --out "tmp/half_coast_shipping_rail_snap_report.json"
```
