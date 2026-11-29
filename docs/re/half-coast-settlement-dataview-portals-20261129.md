# 半海湾 8192 单城收入结算、统计图裁剪与海空入口对照复核（2026-11-29）

本文对应 `docs/re/half-coast-map-handoff-20261129.md` 中的预算结算现象与三项待对照原版机制，按**新城初始化**、**载入旧城（EGB 迁移）**、**地图包资源覆盖**与**运行时指令修正**四层给出原版参照（三一岬东岸 `Cape Trinity` / site `1026`，模板 `08068AED:DACB5A49:031BDB87`）、资源 TGI、二进制地址与独立复核工具 `probes/runtime/half_coast_settlement_and_dataview_audit.py`。

---

## 一、预算小时结算与贸易/观光分流机制（为什么“产生收入却未入账，贸易不受影响”）

### 1. 资金入账的三条独立规则链路

在 `SimCity-Scripts_287520926.package`（主规则表 `08068AEB:40800200:622B9CD7`，主配置 `00B1B104:40800200:622B9CD7`）与 `SimCity_Game.package`（预算界面 `67771F5C:40464200:7CCC548C`）中，现金 `Simoleons`（`0x37964372`）的增减并非经过同一入口，而是分为三条独立路径：

| 业务类型 | 规则与宿主属性 | 触发时钟 / 条件 | 写入目标 Bin | 是否经过小时预算净额结算 |
| --- | --- | --- | --- | --- |
| 煤炭 / 大宗贸易出口 | 贸易站/贸易港 `UnitRules`（池偏移 `0x161070..0x16A2F0`） | 货运交割事件（`0xBE2C0EB3`） | **直接累加 `Simoleons`（`0x37964372`）** | **否**（即时入账，不受预算与控制器缺失影响） |
| 可放置市政建筑直接维护 | 建筑自带 `UnitRules`（池偏移 `0x03987C..0x03CE38`） | 建筑自身周期计数 | **直接扣减 `Simoleons`（`0x37964372`）** | **否**（因此维护扣款始终生效） |
| R/C/I 九档税率收入 | 常驻单位 `Telemetry`（`00B1B104:40E0C000:484E6E46`，属性 `0x08080D58` 共 75 条 `UnitRule`：`0x13F4AF41..0x13BAC3EC`） | 小时脉冲 `0xD5A08F93`（周期 `30` ticks = 1 游戏小时） | 更新 `WithTaxes` 并汇入全局 **`Income`（`0x107FCDCC`）** | **是**（依赖 `0x12082F46` 净额结算） |
| 地标 / 赌场观光收入 | 地标基类 `00B1B104:40E0C700:C14044C4`（`0x59BC6274 -> 0x16BDDD02 -> 0x8DC38C00`）、赌场基类 `00B1B104:40E0C700:3B8EEF5B`（`0xA9E1FF45 -> 0x3ADA8373 -> 0x56EB692B`） | 游客消费实时写入分项 Bin；按 `0xD5A08F93` 相位汇入 `Income` | 先写 `IncomeFromLandMarks`（`0x50A5873F`）/ `IncomeFromCasinos`（`0x4E1450B0`），再汇入 **`Income`（`0x107FCDCC`）** | **是**（UI 直接读 `0x50A5873F`/`0x4E1450B0` 显示“已产生收入”，但现金入账依赖 `0x12082F46`） |
| 游乐场门票与游乐设施 | 游乐场基类 `00B1B104:40E0C700:1673ECCA`（`0x69A68840`、`0x0967F6C2` 等） | 维护费按小时 `0xD5A08F93` 计入 `Expenses`；利润统计按日时钟 `0x12952639`（周期 `720` ticks = 1 游戏日）滚动 | 本地日利润写入 **`AmusementParkProfit_Today`（`0x6FFC3AF8`）**，午夜滚入 `Yesterday`（`0xA6B9774F`） | 面板显示本地当日累计，**不走每小时预算表分项** |

### 2. 小时净额结算链 `0x12082F46` 为什么表现为“观光/税收有显示但现金不涨”

预算模块 `00B1B104:40E0C700:1C75043F` 的属性 `0x0A989AFA` 注册了 11 条 `GlobalRule`（在 `cEcoSimulator::PostLoad` `0x5D58E5 -> 0x619010` 挂载）：

1. 在每个游戏小时起点（`0xD5A08F93` 相位 `0.00`），`0x7001ED21` 与 `0x94CCB00E` 将 `IncomeFromCasinos`（`0x4E1450B0`）与 `IncomeFromLandMarks`（`0x50A5873F`）滚入历史累计（`0x77C12E8E` / `0xDA3D3577`），水电污垃跨城买卖规则（`0xC7C44A73`、`0xC3635510` 等）同步写入 `Income`（`0x107FCDCC`）与 `Expenses`（`0xED995A56`）。
2. 在同一小时的相位 `0.05`（池偏移 `0x70B50`：`0.05f` × `0xD5A08F93`），核心结算链 `0x12082F46 -> 0x7C910091 -> 0x7094D9A7 -> 0xD11C328B -> 0xC974BE8C -> 0xC8D0B57C` 执行净额抵扣：
   $$\text{AdjustedIncome} = \max(0,\; \text{Income} - \text{Expenses}), \qquad \text{AdjustedExpenses} = \max(0,\; \text{Expenses} - \text{Income})$$
   仅当汇总后的总 `Income`（`0x107FCDCC`）**大于**全城总小时维护支出 `Expenses`（`0xED995A56`）时，`0xC8D0B57C` 才会把净盈余 `AdjustedIncome`（`0xDEC2928E`）加到 `Simoleons`（`0x37964372`）。

由此可直接解释联测中的全部现象：

- **旧包（`9b637f62`）与既有存档（含东岸 421 单位存档）**：初始单位表为空，缺少 `Telemetry`（`0x484E6E46`）。手动拖动税率滑条只触发一次界面重算，后续每小时 R/C/I 税款不会写入 `Income`（`0x107FCDCC`）；同时全城道路、水电、服务与游乐设施每小时仍照常向 `Expenses`（`0xED995A56`）累加维护费。此时地标/赌场即使产生观光收入并显示在预算面板（`0x50A5873F` / `0x4E1450B0`），只要观光单项小于全城总 `Expenses`，净额 `AdjustedIncome` 恒为 `0`，表现为“税收、观光都显示产生了收入，但每小时没有结算进总资金，只有贸易出口正常加钱”。
- **高速走廊（`X = +2048`）建筑的 `EcoMap` / 全城 `Zone` 越界耦合（新城与旧城共有）**：如下文第二节所示，`cEcoSimulator` 的世界包围盒 `0x07E0AC05` 仍固定在 `±1024m`，导致位于 `X > +1024m`（含 `X = +2048m` 南北高速沿线全部地块）的建筑在 `cEcoUnit::UpdateMapPosition`（`0x61D560`）中算出的生态格坐标 `cell_x >= 512`，落在 `512²` `EcoMap` 与全城 `Zone[0]`（`0x79D35EC4`）之外，进一步破坏依赖格网/全城 Zone 聚合的模拟与统计。
- **原版常驻单位完整性**：`00B1B104:40800200:622B9CD7` 的 `DefaultUnits` 同时声明了 `slot 0` `0xE9708DA6`（含 4 条基础规则 `0xA8D276C5`、`0x4F949B7E`、`0x5E539CF3`、`0x6D1F7FE2`）与 `slot 1` `0x484E6E46`（`Telemetry`），三一岬东岸 `031BDB87` 还常驻 `0xEAD38A03`（`CityBox`，`bin 0x29BFE583 = 1026`）、`0xFDC12539`（`Map Handler`，118 项状态 bin）与 `0x9085E5AC`（`SimCity.exe` `0x7AD89E` / `0x846583` 显式豁免单位）。

### 3. 修复建议（区分新城初始化与旧城 EGB 迁移）

1. **旧城存档迁移（载入旧城层）**：使用本 PR 提供的 `probes/runtime/half_coast_settlement_and_dataview_audit.py migrate-egb`（或按第五节第 3 小节迁入独立模块 `sc_properties::region_state::migrate`），从三一岬 `031BDB87` 提取常驻控制器与区域入口单位注入既有 `.egb`：
   - 保留既有全部玩家建筑记录、EcoMap、路径、Zone、全局 Bin 与尾部状态字节；
   - 自动分配空闲 slot、递增并回写头部 `next_uid`，重映射入口连接槽位，幂等可重入。
2. **新城初始化（`bootstrap.rs`）**：除 `0x484E6E46` 外，建议一并保留 `0xE9708DA6`、`0xEAD38A03`（`site = 1026`）、`0xFDC12539`、`0x9085E5AC` 及单城区域入口组（见第三节）。

---

## 二、部分统计图与模拟格网仍局限于 2048m（`±1024m`）的完整清单

排查确认，剩余 `2048m`（`±1024m`）截断并非单一渲染常量，而是由 **1 处 `cEcoSimulator` 主世界包围盒属性 + 1 组 Swarm 粒子/地图资源包围盒 + 3 处 `SimCity.exe` 图层常量**共同组成：

### 1. 根因一：`cEcoSimulator` 世界包围盒属性 `0x07E0AC05`（同时影响统计图、单位格网映射与岸线边界）

- **属性位置**：`SimCity-Scripts_287520926.package` → `00B1B104:40800200:622B9CD7` 偏移 `0x70..0x98`，属性 `0x07E0AC05`（类型 `0x0039` `BoundingBox`），原版值为 `[-1024.0, -1024.0, -1024.0] .. [+1024.0, +1024.0, +1024.0]`。
- **读取与派生函数**：`SimCity.exe` `0x5E90B2..0x5E913C`（`cEcoSimulator::Init`）：
  - 注意：`0x5E8F93` 已将当前城市环境属性 `CityEnvironment`（`00B1B104:<city_group>:494F8678`）加载在寄存器 `ebx`（`[0xE4FFC4]`），并对 `0x0AF6BABC`、`0x0AF6BABE`、`0x0E83FE38` 执行了“先查 `ebx`（城市环境）、再回退 `ebp`（全局脚本配置）”的隔离读取；
  - 唯独在 `0x5E90B9` 读取 `0x07E0AC05` 时直接 `push ebp`（仅读 `00B1B104:40800200:622B9CD7`），写入 `[esi + 0x41C..0x430]`（虚函数 `vtable + 0xAC` → `0x5E4390` `GetWorldBounds`）及首格包围盒 `[esi + 0x434..0x448]`（`vtable + 0xB0` → `0x5E43A0` `GetCellZeroBounds`）。
- **下游截断影响（已通过 Unicorn 在 `0x61D560` 实测重放验证）**：
  1. **数据视图底图半幅（`0x8178E3`、`0x817908`）**：取 `(max - min) * 0.5` 作为统计图层世界半幅，固定得到 `1024m`（仅覆盖中心 `2048m`）。
  2. **数据视图等高线/热力跨度（`0x830863`）**：取 `(|min| + |max|) * 0.5` 计算热力图范围，固定为 `1024m`。
  3. **数据视图建筑柱状条与标记裁剪（`0x846580..0x8465F6`、`0x824E12..0x824E3A`）**：遍历建筑生成头顶统计柱/图标时，除 `0x9085E5AC` 与 `0xEAD38A03` 外，凡世界坐标超出 `vtable + 0xAC`（`±1024m`）的单位直接跳过（`jb 0x84674d`）。
  4. **单位到 `512²` `EcoMap` 格网映射失真（`0x61D560..0x61D675`）**：在 `X = +2048, Y = 0`（半海湾高速中心）处，按 `±1024m` 算得 `mapUV = (1.50, 0.50)`、`ecoCell = (768, 256)`，越出 `512²` 范围；改为 `±4096m` 后恢复为 `mapUV = (0.75, 0.50)`、`ecoCell = (384, 256)`。
  5. **建造边界校验（`0x7B0222`）**：在放置校验 `0x7AFD30` 内调用 `vtable + 0xAC` 判断城界。
- **按城市环境隔离的修复方案**：
  - **包资源层（`retail.rs`）**：在半海湾城市环境 `00B1B104:E11F2425:494F8678` 中新增属性 `0x07E0AC05 = BoundingBox([-4096.0, -4096.0, -1024.0], [4096.0, 4096.0, 1024.0])`；
  - **运行时层（`0x5E90B2`）**：与相邻属性一致，当 `ebx`（`[0xE4FFC4]`）非空且含 `0x07E0AC05` 时优先从 `ebx` 读取，否则回退 `ebp`。这样原版 `2048m` 城市仍保持 `±1024m`，半海湾 `8192m` 自动生效 `±4096m`。

### 2. 根因二：风力箭头 Swarm 特效 `0x14887404` 发射器与地图资源包围盒（解释“风场全零时旧城界内仍有箭头”）

`docs/re/half-coast-map-handoff-20261129.md` 指出：旧城风场 `0x5B9DB0F3` 全零时，原 `2048m` 范围内依然能看到风力箭头，而范围外无箭头。结构化解析 `SimCity_App.package` 中低/中/高三档特效库 `EA5118B0:40804300:622B9CD7`、`EA5118B0:40804301:622B9CD7`、`EA5118B0:40804302:622B9CD7` 可确认其精确机制：

- 导出项 `0x14887404` 对应 `VisualEffect[0x140]`，仅含 1 个 `VisualBlock`：`(type_code = 13 [DistributeComponent v5], component_index = 3)`。
- 在三档集合的 `DistributeComponent` 段（偏移 `0xB3F5C`，共 16 项，长度 `3928` 字节精确对齐至 `0xB4EB4`）中：
  - `Distribute[3]`（风力箭头，`child = PARTICLE[426]`，`density = 100`）在偏移 `0xB428F` 处硬编码发射半幅 `source_size = 1024.0f`（`0x44800000`），并绑定 `emit_map = 0x08DDA00C`；
  - `Distribute[4]`、`Distribute[5]`（地表污染/病菌等同类全局粒子层，偏移 `0xB437A`、`0xB4465`）同样硬编码 `source_size = 1024.0f`，绑定 `0xE94963A1` / `0x08DDA00C`；
  - 同集合的 `Swarm::cMapResource` 段（`resource type_code = 0`，偏移 `0xBB12D`，6 项 × `135` 字节：`0xD727F8E0`、`0x59F8A186`、`0xCD5C0E4C`、`0xA81520B5`、`0x08DDA00C`、`0xE94963A1`）在各自 `+21` 字节处均硬编码世界范围 `[-1024.0, -1024.0, +1024.0, +1024.0]`。
- 因此，箭头粒子始终由 Swarm `Distribute[3]` 在 `[-1024..+1024]` 内生成，风场贴图 `0x5B9DB0F3` 只在着色器中控制箭头朝向与风速缩放——当 `0x5B9DB0F3` 全零时，粒子仍以默认朝向生成在旧 `2048m` 方框内。
- **修复方案**：
  1. **包资源覆盖**：用 `expand-swarm`（或新增 `sc-properties` 模块）将 `EA5118B0:40804300..40804302:622B9CD7` 中 `Distribute[3..5]` 的 `source_size` 与 `cMapResource[0..5]` 的 `bounds` 扩展至 `4096.0f`（注意：与 `0469A3F7` 表面 shader 一样属于全局实例，需放入仅在 `8192m` 环境挂载的配套覆盖包中，并在测试前清理 `GraphicsCache.package`）。
  2. **运行时风场着色器原点回退（`SimCity.exe` `0x8173F2`、`0x817525`）**：两处在绑定风场纹理（参数 `0x101`）与世界原点（参数 `0x206`）时，若 `byte [terrain + 0x27990] == 0` 会回退加载 `[0xD229EC] = -1024.0f`；需确保半海湾激活时走 `[terrain + 0x252C4] = -4096.0f` 分支或同步替换该回退常量。

### 3. 根因三：其余 `SimCity.exe` 统计图层硬编码点位汇总

| 子系统 | `SimCity.exe` 地址 | 原版指令 / 常量 | 现象与修复建议 |
| --- | --- | --- | --- |
| `cEcoSimulator` 世界包围盒加载 | `0x5E90B9`（虚表 `+0xAC` `0x5E4390`、`+0xB0` `0x5E43A0`） | 仅从 `ebp`（`622B9CD7`）读 `0x07E0AC05`（`±1024.0f`） | 统计图底图（`0x8178E3`）、热力跨度（`0x830863`）、建筑柱条裁剪（`0x84659E`）均锁在 `2048m`；改为优先从 `ebx`（`CityEnvironment`）读取 `0x07E0AC05` |
| 风场着色器世界原点回退 | `0x8173F2`、`0x817525` | `movss xmm0, [0xD229EC]`（`-1024.0f`） | 当 `[terrain + 0x27990] == 0` 时风向采样原点偏回 `-1024m`；确保读取动态地形半幅 `-4096.0f` |
| `UnitZones` 服务半径圆环投影 | `0x833D89`、`0x833D9E`、`0x833E15`、`0x833E2A`（位于 `0x833D10`） | `fld dword ptr [0xD037FC]`（`+1024.0f`）/ `[0xD229EC]`（`-1024.0f`） | 警局/消防/医疗/学校/水电径向覆盖圆环在 `±1024m` 外偏移或裁剪；改为按当前城市世界半幅缩放 |
| 建筑统计柱条 `int16` 顶点量化 | `0x81A11A`、`0x81A27D..0x81A34C`（位于 `0x81A080`） | `[0xD23738] = 2048.0f`，缩放因子 `[0xD02458] = 64.0f` 写入 `int16` | 当世界坐标超过 `±512m / ±1024m` 归一化范围时 `int16` 饱和溢出；需同步按世界跨度 `8192.0f`（或缩放因子 `16.0f`）归一化 |

---

## 三、水边码头放置条件与海运路径对照（`水边无法放置码头`）

游戏内三类水运设施使用两套不同的放置判定机制（与城市卡 UI 展示字段 `shipping=false` 无直接放置耦合）：

### 1. 渡轮码头（Ferry Terminal，`00B1B104:40E0C000:C6C4E7D7`）的 R1 复核

- 此前把 `0x09AE19D7 = 375` 解释为吸附距离有误。它在住宅、学校等原版模拟单位上同样用于维护费。`0x0AFE27B1` 属于单位类别；仅凭其值等于航道类别不能推出放置工具以此筛选路径。
- 在联测安装的 SimCity_Game.package 中，渡轮码头非模拟单位 `40E1C000:C6C4E7D7` 设置 `0x0DB8ACB9 = true`。开发版符号函数 `cToolPlop::cPropData::FillFromNonSimUnitProps` 将该字段映射到标志 0x20。`GetInPathSnapPoints` 先用当前放置工具的路径过滤器搜索附近路径，然后检查有效 zoning lot 的路径槽号、stamp 和有效参数区间，在路径上求候选位置。`FilterSnapPoints` 再验证具体放置条件。还未取得零售版这次鼠标预览实际淘汰候选的步骤。
- 地区 16 的东岸存档确认 `F2C46AA3` 航道保存于路径槽 1；同次运行的只读快照在槽 1 上发现 63 条 parcel，不能将 parcel 数量当成上述 zoning lot 或最终捕捉点的数量。R1 海岸在 X=0，航道中心在 X=-220。原版路径 `04F90CCD` 的 `0x0BD81A2D` 表为空，不能因它也出现在三一岬就认定它提供渡轮捕捉类别。
- R1 实测否定了“距岸 220 米预置主航道即可落地”的预测。应按实际选中的设施区分渡轮总站、游轮码头与贸易港船坞，对照放置工具的路径过滤器、附近候选与最终拒绝位置。

### 2. 贸易港船坞 / 游轮码头（Cargo Ship Dock `0xE0D7286F`、Cruise Ship Dock `0x31A5448E`）—— 依赖岸线吸附与 `0x07E0AC05` 城界

- **二进制判定链**：
  - `0x7A03E0` 读取布尔属性 `0x0C8EE89B`（岸线吸附），置位 `[esi] |= 0x200`；`0x7A0419` 读取 `0x0DC08E55`；`0x7A0449` 读取探水距离 `0x0C8EE92F`（贸易港船坞为 `600.0m`，游轮码头 `40E1C000:31A5448E` 为 `72.0m` 并要求 `375.0m` 内存在陆路 `0xAC12C904`）。
  - `0x7A627B` 调用 `0x7B1A10 -> 0x7AFD30`：若失败且 `eax & 0x200 != 0`（`0x7A62A2`），直接返回拒绝码 `0x0B`。
- **半海湾受阻原因**：
  1. `0x7AFD30` 内部在 `0x7B0222` 调用 `cEcoSimulator::GetWorldBounds()`（`vtable + 0xAC`，即 `0x07E0AC05` = `±1024m`）做城界与水深格网采样；当 `0x07E0AC05` 未扩至 `±4096m` 时，`Y ∉ [-1024, +1024]` 的全部海岸线直接被城界检查拦截，且 `512²` 水深图 `WaterDepth` 被压缩映射到 `±1024m` 内（每格变成 `4m` 而非 `16m`），导致 `X = 0` 岸线处的模拟水深采样与地形水面错位；
  2. 游轮码头若距 `X = +2048m` 主高速超过 `375m` 且岸边尚未铺设普通道路，还会触发 `0xAC12C904` 陆路距离限制（需先向岸边引一条道路再放置）。

---

## 四、市政机场与飞艇站起降条件对照（`机场与飞艇无法起降`）

### 1. 原版三一岬东岸（`031BDB87`）路径核对结论：无需预置空中 `EcoPath`

逐项解码 `031BDB87` 全部 31 条 `EcoPath`（仅含高速 `0x017A430A`、铁路 `0x7B7A0394`/`0x6F140E38`/`0xC24E2FF4`、水运 `0xF2C46AA3`/`0x04F90CCD` 及连接匝道 `0xBFE01791`/`0x82E62CA6`/`0x173E62C1`/`0x7BCA0112`/`0x61DC7636`）：**原版可正常运营市政机场（`0x6EC857E9`）与飞艇站（`0x053D783A`）的城市模板中不存在任何预置空中 `EcoPath` 样条线**。固定翼飞机与飞艇均在运行时动态生成进离场轨迹，不需要在 `EcoPathSet` 中手工铺设航线。

### 2. 首次派机与客货到达的真实依赖：区域空中入口单位拓扑

机场与飞艇站的派机/接客规则（如通勤与观光载具调度规则 `0x5C3FACF2`，载具类型 `[2, 7, 14, 19, 29, 37]`）依赖城市初始单位表中的**区域连接拓扑**。三一岬东岸 `031BDB87` 预置了以下关联单位，而当前半海湾 `bootstrap.rs` 将其全部裁掉了：

| 原版三一岬 slot | 单位属性 ID | 名称 / 职责 | 关键 Bin 与双向连接关系 |
| --- | --- | --- | --- |
| `8` | `0xFDC12539` | `Map Handler`（地图与区域状态句柄） | 含 118 个初始状态 bin |
| `11` | `0xF9CB4467` | 区域辅助节点 | 位于南边界 `(0, -4000, -55.3)` |
| `12` | `0xC557A5D1` | `The Region`（区域全局代理） | 位于北边界 `(0, 4000, -55.3)`，含 3 个区域 bin |
| `15` | `0x4109A3CD` | `Trading_City_Connection`（本城区域交换枢纽） | `bin 0x29BFE583 = 1026`（绑定东岸 site UID），`conns = [16, 17, 18, 19]` |
| `16` | `0xA70FD2CA` | 公路区域入口（Road Portal） | `conns = [15]`（置于半海湾南端高速入口 `(2048, -4032, -846)`） |
| `17` | `0xA30B4F58` | 铁路区域入口（Rail Portal） | `conns = [15]` |
| `18` | `0xB9426ECA` | 水路区域入口（Boat Portal） | `conns = [15]`（置于西侧海域 `(-1024, 0, -870)`，供渡轮/游轮/货船进出） |
| `19` | `0xC069767C` | **空中区域入口（`Region by Air`）** | `conns = [15]`（置于 `(2048, 3800, -155.3)`，供市政机场与飞艇站进离场） |

缺少 `0xC069767C` ↔ `0x4109A3CD`（`bin 0x29BFE583 = 1026`）及 `0xFDC12539` / `0xC557A5D1` 时，区域航空客流与观光飞艇没有合法远端源汇节点，表现为跑道/停机坪建好后始终无法触发首次到达与起降循环。

---

## 五、复核命令与分步接入建议

### 1. 本仓库离线探针自测与实包复核

```powershell
# 1. 运行结算模型、EGB 无损迁移幂等性、0x07E0AC05 坐标越界与 Swarm 扩容可逆性单元测试
python -m unittest discover -s probes/runtime -p "test_half_coast_*.py" -v

# 2. 检查任意解压或 gzip 压缩的城市 .egb（新档或既有存档）缺失的常驻控制器与入口
python probes/runtime/half_coast_settlement_and_dataview_audit.py diagnose-egb <city.egb>

# 3. 将三一岬 031BDB87 的核心控制器 + 海陆空入口无损迁移至既有城市存档（输出使用 xb 拒绝覆盖已有文件）
python probes/runtime/half_coast_settlement_and_dataview_audit.py migrate-egb <target_save.egb> <cape_trinity_031bdb87.egb> tmp/migrated_city.egb

# 4. 对 SimCity.exe 核验全部 2048m 统计图/岸线指令点位，并用 Unicorn 重放 0x61D560 格网映射
python probes/runtime/half_coast_settlement_and_dataview_audit.py audit-exe <SimCity.exe>
```

### 2. 建议接入顺序与实机验收口径

1. **第一阶段（`0x07E0AC05` 世界包围盒隔离 + 旧档/新档单位补齐）**：
   - 在半海湾城市环境 `00B1B104:E11F2425:494F8678` 写入 `0x07E0AC05 = BoundingBox([-4096, -4096, -1024], [4096, 4096, 1024])`，并在运行版 `0x5E90B2` 优先读取 `ebx`（`CityEnvironment`）；
   - 对既有测试存档执行 `migrate-egb`（或在 `bootstrap.rs` 补齐 `DONOR_STARTER_SLOTS_CORE + DONOR_STARTER_SLOTS_PORTALS` 后开新档）。
   - **验收**：默认 9% 税率下跨整点观察 `Simoleons`（`0x37964372`）按 `AdjustedIncome` 净额入账；`X = +2048` 高速两侧建筑统计柱条与热力图层覆盖全图；海岸线铺路后可放置贸易港船坞/游轮码头；市政机场与飞艇站完成首次到达、降落与离场。
2. **第二阶段（海上航道 `0xF2C46AA3` + 风力箭头 Swarm 包围盒 + `UnitZones` 圆环）**：
   - 在 `bootstrap.rs` 的 `EcoPathSet` 增加第 2 条路径 `0xF2C46AA3`（沿 `X = -220, Y = -4096..+4096, Z = -870`），验收渡轮码头吸附落地；
   - 在半海湾配套表面/特效覆盖包中加入 `expand-swarm` 生成的 `EA5118B0:40804300..40804302:622B9CD7`，隔离旧 `GraphicsCache.package` 后冷启动验收 `±1024m` 外的风力箭头显示，并在运行版补齐 `0x8173F2`/`0x817525` 与 `0x833D89..0x833E2A` 动态半幅读取。

### 3. `sc-properties` 模块化接入映射

为保持既有已验证模块分支不变，建议在 Rust 侧按独立子模块增量接入：

- `crates/sc-properties/src/region_state/migrate.rs`：复用 `read_state_observing_units` 与 `map_reader` 结构化定位单位表区间与头部 `next_uid`，按 `DONOR_STARTER_SLOTS_CORE` / `DONOR_STARTER_SLOTS_PORTALS` 注入缺失记录并重映射 `connected` 槽位（逻辑与 `migrate_city_egb_starters` 一一对应）。
- `crates/sc-properties/src/swarm_distribute.rs`：在 `SwarmCollection::parse` 基础上新增 `DistributeComponent`（`type_code == 13, version == 5`，固定尾部 `83` 字节）与 `cMapResource`（`resource type_code == 0, version == 0`，步长 `135` 字节，`+21` 处 `4 × f32` 包围盒）解析与写回，由表面/特效配套包构建入口按需调用。
- `crates/sc-properties/src/region_authoring/retail.rs`：在写出城市环境 `id(PROP, city_group(), ENV)` 前追加 `0x07E0AC05` `BoundingBox` 属性，供运行版 `0x5E90B2` 按城市环境读取。

