# EA57–EA61 8K 内存失败、三倍速挂起/崩溃与 Traffic64 接管率根因审计与修复说明

日期：2026-12-27 · 基线：`dev/native-sdk` (`00d7c045`) · 对照存档：`SimCity-57EA-8K-morning.zip`（8192 m / 约 80 万人口早高峰，`ticks = 50,543`）

---

## 一、80 万人口 8K 实测存档（`state_file_50543_1798356913701.egb`）逐字节拆解与上限核对

对 `SimCity-57EA-8K-morning.zip` 中的城市存档 `27/1026/state_file_50543_1798356913701.egb` 按 `GB::cEcoGame::Read`（`0x005ed820`）做逐字节解析（0 尾字节误差）：

- **体积**：压缩 `3,734,767 B`（`3.56 MiB`） → 解压 **`50,841,382 B`（`48.49 MiB`）**，膨胀 `13.61×`。
- **关键结构**：
  - **EcoMaps**：`36 × 512×512`（`36.00 MiB`，占解压体积 `74.25%`；为原版 256² 的 4×、128² 的 16×）。
  - **Units**：`2,785` 存活单元 / `2,829` 槽位，`568,895` 单元资源桶（单单元最高 `1,026` 桶）。
  - **PathSet**：`1,939` 道路段（`3,878` 有向路段）、`818` 路径、`1,729` 控制点、`3,380` 切线。
  - **mAgents**：`21,902` 存活代理 / **`40,202` 槽位**（`18,300` 空闲槽），`551,433` 代理资源桶：
    - 乘用/通勤车辆 `5,449` + 服务/重载/公交车辆 `208+` → **`~5,657+` 活跃道路车辆**；
    - 行人/市民代理 `~12,881`（其中 `0x6cbcbf58` 占 `8,379`，`-> 0xf7989474` 占 `4,502`）；
    - 水电污水等公用设施微代理 `3,068`；特殊/区域/DLC 代理 `~296`。
  - **ServerDelta_2**：`16,944` 条待处理增量（`0.39 MiB`）。

### 与 SDK 硬上限的直接碰撞

| 缓冲 / 上限 | 位置 | 原值 | 800K 8K 存档实值 | 影响与本 PR 处理 |
|---|---|---:|---:|---|
| `SaveView::maxDecoded` | `sdk_save_view.h` | `32 MiB`（大档上限 `64 MiB` 仅查总虚拟内存 `>= 512 MiB`） | **`48.49 MiB`** | `sc_save::Save::parse` 校验峰值需约 `64 MiB` 连续 `Vec<u8>`；碎片化 32 位 VA 下易触发 OOM。**已加 `largestFree >= 128 MiB` 连续区准入检查。** |
| `Reservations::slots` | `sdk_lane_choice.h` | `4,096`（512×8） | **`~5,657+` 车辆（超容 +38%）** | 早高峰预留表持续溢出驱逐。**已扩至 `8,192` 槽（1024×8，仅增 131 KiB）。** |
| `motion48::Mirror` + `Shared` | `sdk_vehicle_batch.h` / `sdk_traffic64.h` | `~13.2 MiB` + `10.43 MiB` | `~24 MiB` 常驻 32 位 VA | `motion48::storage` 原先在切城/卸载时从不释放。**已在 `terrainInit` / `terrainEnd` 释放。** |
| `files::freeWindows[64]` | `sdk_files.h` | 最多 `16 MiB`（`64 × 256 KiB`） | 进城加载后永不回收 | **已新增 `trimFreeWindows()`，在 Vulkan 初始化前与切城时释放。** |

---

## 二、问题 1：进 8K 地图报错「記憶體配置失敗」（32 位 VA 耗尽 / 碎片化）

### 1. 二进制确认：并非缺 LAA，而是 4 GiB WOW64 虚拟地址空间被叠加挤爆

- 磁盘版 `SimCity.exe` 与运行期镜像的 PE 头均为 `Machine = 0x014C`、`TimeDateStamp = 0x69EBFE4D`、`Characteristics = 0x0123` —— **`IMAGE_FILE_LARGE_ADDRESS_AWARE` (`0x0020`) 已开启**（拥有 4 GiB WOW64 用户态 VA，不是 2 GiB）。
- 报错弹窗对应原版两处精确句柄（语言包表 `0xfb5e0d8c`）：
  1. **`0x00415ce0`**（EA PPMalloc `GeneralAllocator::SetMemoryFailureFunction`，注册于 `0x0041a64e -> 0x008e4dc0`）：触发字符串 **`0x000003EE`**（`"%d位元的記憶體配置失敗。《模擬城市》將關閉。"` / `"Memory allocation of %d bytes failed. SimCity™ will now exit."`）后 `_exit(8)`。
  2. **`0x0047c070`**：RenderWare 创建 raster / VB / IB（`0x47c1e0` / `0x47c280` / `0x47c300` / `0x47c3a0`）失败（含 `D3DERR_OUTOFVIDEOMEMORY` 经一次 `EvictManagedResources` 重试仍失败），触发 **`0x000003F0`**（`"無法分配顯示卡資源"`）后 `_exit(8)`。

### 2. EA60/EA61 引入的 32 位 VA 叠加链

在原版 8K 城市（36×512² EcoMaps + 1024×1024 地形高度/法线 RT + 2048×2048 邻城代理 + 游戏堆）之上，EA60/EA61 运行时在**同一 32 位进程**内无准入门槛地叠加了：

1. **`proxy.cpp` 无条件启用 `Direct3DCreate9On12`**：没有任何 `ullAvailVirtual` / 最大连续空闲区（`largestFree`）检查，也没有环境变量退回开关；一旦选入 9On12，后续出现分配失败无法退回原生 D3D9。
2. **`sdk_vulkan.h` + `vulkan.rs` 同进程加载 32 位 `vulkan-1.dll` 与全部已安装 32 位 ICD**：混合双显卡笔记本（如 RTX 5060 Laptop + 核显）调用 `vkCreateInstance` + `enumerate_physical_devices` 会同时把多个 32 位图形驱动 ICD 映射进 32 位进程；叠加 D3D12 共享堆（`2 × stride × height`：1080p `15.8 MiB`、4K `63.3 MiB`、8K `512 MiB`）与 3 组命令分配器。
3. **加载期未回收缓冲 + 48.5 MiB EGB 临时解码峰值 + 理论上限约 146 MiB 常驻 SDK 缓存**：`SaveView` 大档校验需 ~64 MiB 连续 `Vec<u8>`，同时 `sdk_files.h` 保留最多 16 MiB 空闲文件窗、`motion48::storage` 跨城不释放，`sdk_load_accel.h`（`texTtl::update`）在 Phase 2/6 无视 VA 余量抑制纹理 TTL 淘汰。
4. **`sdk_vulkan.h` 析构顺序缺陷**：原 `Resolve::~Resolve()` 先 `sdk_vk_close` 和 `FreeLibrary(loader)`，之后才等 D3D12 fence，且未在 `queue->Signal` 失败时补发排空 fence。

### 3. 本 PR 已落地的修复

- 新增 [sdk_va_budget.h](../../probes/runtime/native_map_runtime/sdk_va_budget.h)：提供 `GlobalMemoryStatusEx` + `VirtualQuery` 最大连续 `MEM_FREE` 扫描，以及 9On12、Vulkan Resolve、大存档解码三条准入策略。
- [proxy.cpp](../../probes/runtime/native_map_runtime/proxy.cpp)：调用 `Direct3DCreate9On12` 前先经 `sdk_va::canUse9On12()` 检查（默认要求 x86 总空闲 VA `>= 768 MiB` 且最大连续空闲区 `>= 256 MiB`，支持 `OPENSCP_DISABLE_9ON12=1` / `OPENSCP_DISABLE_VULKAN=1` 退回系统原生 D3D9）。
- [sdk_vulkan.h](../../probes/runtime/native_map_runtime/sdk_vulkan.h) & [vulkan.rs](../../tools/sdk-map-bridge/src/vulkan.rs)：在 `LoadLibraryExW(L"vulkan-1.dll")` 和 `CreateHeap` 前先调用 `sdkTrimLoadCaches()` 释放瞬态加载缓冲，并校验 `admitVulkanResolve()`（x86 默认要求 `>= 512 MiB` 总 VA、`>= max(128 MiB, sharedBytes + 64 MiB)` 连续区，且默认拒收 `> 4096` 边长的 8K 后备缓冲除非 `OPENSCP_VK_ALLOW_8K_BACKBUFFER=1`）；修复 `Resolve::~Resolve()` 为**先排空 D3D12 队列再销毁 Vulkan 与卸载 DLL**；抽出 `required_bytes()` 并补全 Rust 单测。
- [sdk_files.h](../../probes/runtime/native_map_runtime/sdk_files.h) / [sdk_save_view.h](../../probes/runtime/native_map_runtime/sdk_save_view.h) / [sdk_load_accel.h](../../probes/runtime/native_map_runtime/sdk_load_accel.h) / [runtime.cpp](../../probes/runtime/native_map_runtime/runtime.cpp)：新增 `files::trimFreeWindows()`、`motion48::clear()`（切城/卸载自动释放），大存档校验增加连续 VA 门槛（`largestFree >= 128 MiB`），且低 VA（`< 512 MiB`）时不再抑制原版纹理 TTL 淘汰。

---

## 三、问题 2：8K 早高峰三倍速/二倍速 `AppHangB1` 挂起与崩溃

在 `SimCity-57EA-issue(1).md` 中，末次审计记录里方向传播与车道任务均已完成且 `pending_acks == 0`，说明阻塞发生在 **Traffic64 邮箱之外的主线程模拟/回调或生命周期路径**。静态审计与零售二进制反汇编共同定位了两类根因：

### 1. 本 PR 已直接修复的 SDK 数据契约与生命周期缺陷

1. **EA47 处理器表回调中途收缩导致越界/悬空解引用**（[sdk_simulation.h](../../probes/runtime/native_map_runtime/sdk_simulation.h) `runFrame47`）：原实现仅在循环前读取一次 `count = (word(g+0x268) - word(g+0x264)) >> 2`，后续迭代只重读基址而不复核新长度。已改为每轮重读并校验 `[begin, end)` 对齐、长度与非空处理器指针。
2. **EA55 车辆排序快路径未先校验单条列表起止指针**（[sdk_vehicle_substep.h](../../probes/runtime/native_map_runtime/sdk_vehicle_substep.h) `sortLists`）：原先遇到 `start == 0 && end != 0`、反转区间或非 20 字节倍数时仍直接传入原生 `ascending`/`descending`。已改为前置校验全部列表范围，异常时整批回退原版 `native(obj)`。
3. **EA54 容量增量在回调收缩数组后仍按旧 `count` 越界访问**（[sdk_capacity_delta.h](../../probes/runtime/native_map_runtime/sdk_capacity_delta.h) `updateCapacity`）：回调使 `rows.load()` 失败或 `rows.count` 缩小时，原后缀循环仍走到旧 `count`。已改为 `load` 失败即止、收缩时严格以 `min(count, rows.count)` 封顶并逐行复验。
4. **生命周期无限等待与数值硬化**：
   - [sdk_city_thread.h](../../probes/runtime/native_map_runtime/sdk_city_thread.h) `sim17::stop()` 将 `WaitForSingleObject(h, INFINITE)` 改为有界 5 秒等待（超时保持 `exiting=true` 且不释放工作线程仍可访问的状态）；
   - [sdk_rule_clock.h](../../probes/runtime/native_map_runtime/sdk_rule_clock.h) `RuleClock::capture()` 增加 `std::isfinite` 与量级检查，阻断 NaN/Inf 污染 tick 周期；
   - [sdk_pools.h](../../probes/runtime/native_map_runtime/sdk_pools.h) `pools32::regular()` 为 `do/while` 轮转增加最大步数防线。

### 2. 原版零售代码中的两处深层挂起根因（二进制证据，供下一阶段治理）

1. **`0x00727B80 -> 0x00726CC0 -> 0x0072701E` 硬死循环链**：
   - `0x00727B80` 在 `0x00727C20..0x00727CB6` 以**完全相同的 `(start_t, end_t, seg, dir)`** 循环调用 `0x00726CC0`，只要返回值 `hit_t != -1.0f` 就无条件跳回 `0x00727C20`。
   - `0x00726CC0` 在 `0x0072700C` 调用 `0x0076FCD0`（被 `city14::findAgent` 挂钩）；若返回表哨兵（例如环链被 `matchBucket` 截断或桶表变更），`0x0072701E: je 0x007270E2` 会**在不扣减 `[esi+0x1c4]`、不消费容量的前提下直接返回 `hit_t >= 0.0f`**，立刻形成 `pending_acks == 0` 的主线程 100% 死循环（`AppHangB1`）。
   - 同时 `DoSimulatePools` 中遍历另一张哈希表 `esi+0x16c`（`[node+0x38]`，见 `0x7235a0`、`0x726a90`、`0x736080` Pass 2）以及多段剩余距离循环（`0x72d5a6..0x72d629`、`0x72ec50..0x72ecd6`）均无环路/跳数上限。
2. **三倍速无上限子步追赶螺旋（`0x007368E0`）**：
   - `cTransportVehicle::SimulateAgents(dt)`（`0x007368E0`）执行 `while (dt > 0.0f) { step = min(dt, 0.1f); if (step > 2^-16) DoSimulatePools(); dt -= 0.1f; }`，**没有任何单帧最大子步上限**（行人 `0x0074eea0` 则有壁钟自适应限流）。在 80 万人口（112 万资源桶、40,202 代理槽、5,657+ 车辆）早高峰三倍速下，单帧卡顿后累加的 `dt` 会引发连续 6–10+ 次子步，直接饿死窗口消息泵触发 Windows 5 秒无响应判定（`AppHangB1`）。

---

## 四、问题 3：64 位寻路与车辆接管率上不去、结果被丢弃/回退的完整原因与修复

### 1. 零售二进制全部 `PropagateDistances` 调用点盘点（为什么 25% 寻路留在 32 位）

全二进制反汇编证明，共有 **10 处** `[vt+0x08]` 传播调用点：

| 调用点 VA | 所在函数 | 目标池类型 | 传入预算 | 原接管状态与瓶颈 |
|---|---|---|---:|---|
| `0x0083b68e` | `0x0083b630`（常规轮转） | 车辆 `0x89f480` / 行人铁路 `0xc2c370` | `1000` | 车辆进 `owner46`（浅堆受 EA54 8 pop 本地前缀）；行人/铁路未挂钩 `0xc2c370` → **100% 32 位** |
| `0x00720467` | `0x007203a0`（全池刷新） | 车辆 `0x89f480` | `1000` | 进 `owner46`，受 2 ms 超时 + 250 ms 冷却黑洞拖累 |
| **`0x0071eeac`** | **`0x0071edb0`（`DoSimulatePools` Pass 2，`0x72eaba` 调用）** | 车辆 `0x89f480` | **`2000` (`0x7d0`)** | **`sdk_owner46.h` 原硬拒 `budget > 1000`，导致 100% 退回 32 位！本 PR 已按 `<= 1000` 分片全量接管。** |
| **`0x0071ed17`** | `0x0071ec50`（Pass 4，`0x730922` 调用） | 车辆 `0x89f480` | `1000` | 未经 `PoolScope`，原受 `reversePass` 泄漏 + 16 pop 本地前缀影响 |
| **`0x00727e2e`** | `0x00727b80`（4 处调用） | 车辆 `0x89f480` | `1000` | 同上 |
| `0x0083d4e3` / `0x0070c82e` / `0x0071d415` / `0x0071460e` / `0x0071a46c` | 行人 / 铁路交通管理器 | `SC::cPathPool` (`0x00c2c370`) | `1000` / `100` | 结构性未挂钩 `0x00c2c370` → **100% 32 位** |

### 2. 导致已算好的 64 位结果被丢弃/回退的五大工程缺陷及本 PR 修复

1. **`budget = 2000` 被 100% 拒绝**（[sdk_frontier.h](../../probes/runtime/native_map_runtime/sdk_frontier.h) & [sdk_owner46.h](../../probes/runtime/native_map_runtime/sdk_owner46.h)）：在 `frontier()` 中按 `slice = min(budget, 1000)` 循环驱动 `owner46::turn(..., &used)`，不改任何跨进程线协议（与旧 `Traffic64-50.exe` 兼容），即可把 `0x0071edb0` 的 `budget = 2000` 100% 交给 64 位完成。
2. **2 ms 固定超时 + 成功后依然触发 250 ms 黑洞冷却**（[sdk_owner46.h](../../probes/runtime/native_map_runtime/sdk_owner46.h) & [sdk_vehicle_batch.h](../../probes/runtime/native_map_runtime/sdk_vehicle_batch.h)）：
   - `owner46` 原在 `commit` 成功后仍用 `retryAfter` 写入 `now + 250`，导致一次 2.01 ms 的成功调用把接下来 250 ms（约百次寻路）全部踢回 32 位！现已改为：**成功提交一律 `s.ownerRetry = 0`**；默认等待上限提至 `8 ms`（`OPENSCP_OWNER46_TIMEOUT_MS`，范围 `[2, 50]`），超时退避缩短至 `32 ms`。
   - `motion48::submit` 默认超时提至 `6 ms`（`OPENSCP_VEHICLE_TIMEOUT_MS`），单次失败/超时改为仅失效当前 handler（`invalidateHandler(f.handler)`）而非清空全部 4 个 handler 基线；Rust [vehicle_resident.rs](../../tools/sdk-map-bridge/src/bin/traffic64/vehicle_resident.rs) 在 `prepare()` 预分配全部 4 个 handler 的 `65,536` `Span`，避免 2/3 号 handler 首次子步动态分配击穿超时。
3. **`reversePass` 作用域泄漏**（[sdk_frontier_batch.h](../../probes/runtime/native_map_runtime/sdk_frontier_batch.h) & [sdk_pools.h](../../probes/runtime/native_map_runtime/sdk_pools.h)）：原 `PoolScope` 析构未恢复 `reversePass`，导致作用域外直接调用复用过期的 `returnAllowed(mgr, j)`。现已改为 RAII 保存/恢复（嵌套得独立 token，退出最外层恢复 0 强制重算）。
4. **车辆反查 `advance()` 采纳率仅 36.5%（63.5% 被丢弃）**（[sdk_vehicle_batch.h](../../probes/runtime/native_map_runtime/sdk_vehicle_batch.h)）：
   - 根因：Rust 按采集前旧速度计算 `next = d0 + oldSpeed * dt`，原生在 `advance()` 前因刹车/跟车改了速度，导致 `hit[1] != d`，63.5% 全部退回原版 `0x006C6860 -> 0x006C5060`。
   - 修复：对照原版 `0x006C5060` 逐指令实现的 SSE 10 点分段反查 `inlineAdvanceCurve()`，在 `advance()` 先复验 `f->valid()`、`routeEpoch` 与 40 字节曲线一致性：匹配 `hit[1]` 走 worker 缓存并计 `InverseHit`；速度变化但曲线未变且 `d >= 0` 时直接基于 L1 缓存的 `geom.curve` 做逐位一致反查（不虚增 worker `InverseHit`）；曲线/epoch 变化或 `d < 0` 仍回退原生 `inverse()`。同时 `forward()` 在 8 行游标窗未命中时追加整表回绕扫描。
5. **可选关闭浅堆本地前缀**（[sdk_pending64.h](../../probes/runtime/native_map_runtime/sdk_pending64.h)）：新增 `OPENSCP_LOCAL_START=0` 开关，保持默认 EA54 契约的同时允许实测无本地前缀的最大 64 位接管率。

### 3. 32 位宿主 + 跨进程 x64 Worker 的接管率理论边界

即使修完上述全部可避免的丢弃（可使受支持车辆方向寻路接管率逼近 95%–99%），32 位宿主 + 外部 IPC Worker 架构仍存在无法达到全局 100.0% 的结构性边界：

- **未挂钩路径与同步回调**：行人/铁路 `SC::cPathPool`（`0x00c2c370`）、直接 `demandUpdate`/`pairUpdate`/`relax`、单行道反转（同步改 `g`）及容量回调中途改图均需保留在 32 位所有者线程；
- **车道快照时序**：`motion48::submit` 采集在原生 prepass 之前，而车道 `balance()` 执行在原生 prepass 之后，且原版 owner 对安全间距/换道拥有最终否决权，单次换道即令该路段剩余预计算失效；
- **地址空间与零拷贝差异**：只有在原生 64 位主进程中将图形驱动、大存档缓冲与并行寻路工作池置于 `> 4 GiB` 宿主空间、同时零拷贝原地访问 4 GiB 客户区数据时，才能彻底消除跨进程序列化、超时熔断与 32 位 VA 争用。
