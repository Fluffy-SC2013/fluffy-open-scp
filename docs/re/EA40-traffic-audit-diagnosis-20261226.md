# 40-EA 实机审计复核与根因定位报告

> 历史分析。文中故障根因仍待实机验证。41-EA 已移除新增 Present 拦截和 PerfTrace 写盘，旧操作步骤不适用。请参阅 [41-EA 审计口径与交付记录](traffic64-ea41-20261226.md)。

2026-12-26 · 对应复核请求：[EA40-traffic-community-review.md](EA40-traffic-community-review.md)（基线 `4debfc9e` / `9617f486`）

本文按 EA 零售镜像（`TimeDateStamp = 0x69ebfe4d`，`SizeOfImage = 0x00c6e000`）反汇编与 `dev/native-sdk` 源码逐项核验，回答社区复核中的四个核心问题，并在同分支提交对应代码修复与量化观测工具。

---

## 1. 根因一：`route = 0`、`junction = 0`、`lane = 0`（及另外 2 条失活快速路径）

### 1.1 反汇编实锤：EA `SimCity.exe` 在启动阶段显式开启了 SSE FTZ（`MXCSR = 0x9f80`）

在 EA 零售镜像初始化流程中，`0x0041fa86` 调用 `0x0044e550`，后者于 **`0x0044e6e0..0x0044e6f3`** 显式置位 MXCSR 第 15 位（`FTZ = 0x8000`）：

```asm
0x0044e6e0: stmxcsr  dword ptr [esp + 0x10]
0x0044e6e5: mov      ecx, dword ptr [esp + 0x10]
0x0044e6e9: or       ecx, 0x8000             ; 开启 SSE Flush-To-Zero (FTZ)
0x0044e6ef: mov      dword ptr [esp + 0x10], ecx
0x0044e6f3: ldmxcsr  dword ptr [esp + 0x10]
```

因此，真实游戏主线程与模拟线程全程运行在 **`(_mm_getcsr() & 0xffc0) == 0x9f80`**，而非独立 Win32 测试进程默认的 `0x1f80`。

全库共有 **5 处**使用 `(_mm_getcsr() & 0xffc0) != 0x1f80`（或 `== 0x1f80`）的守卫，在实机上被 100% 锁死：

| 源码位置 | 原守卫 | 实机后果 |
|---|---|---|
| `sdk_batch39.h` (`batch39::eligible`) | `(_mm_getcsr() & 0xffc0) != 0x1f80` | `route` 全程 0 投递 |
| `sdk_pending64.h` (`consumePending` / `offerPending`) | `(_mm_getcsr() & 0xffc0) != 0x1f80` | `junction` 全程 0 投递 |
| `sdk_lane_choice.h` (`remoteSpaces`) | `(_mm_getcsr() & 0xffc0) != 0x1f80` | `lane` 全程 0 投递 |
| `sdk_retail.h` (`inside` -> `insideQuad`) | `(_mm_getcsr() & 0xffc0u) == 0x1f80u` | 4 边 SSE 点在多边形测试全程跳过 |
| `sdk_traffic_frame.h` (`orient<false/true>`) | `(_mm_getcsr() & 0xffc0) != 0x1f80` | 车辆/行人朝向缓存全程跳过 |

对照：`sdk_city_thread.h`（`_mm_setcsr(0x1f80u | (t.mxcsr & 0x8040u))`）与 `sdk_rule_clock.h`（`(mx & 0x7f80) != 0x1f80`）此前已经适配了 FTZ，证实实机 `0x9f80` 是已知的正常引擎环境。

### 1.2 修复方式：按位严格匹配硬件 FTZ（同时继续拒绝 DAZ 与非默认舍入）

1. 在 `sdk_retail.h` 统一使用 `supportedMxcsr(mx) = ((mx & 0x7fc0u) == 0x1f80u)`：接受 `0x1f80`（默认）与 `0x9f80`（EA 实机 FTZ），继续严格拒绝 DAZ（`0x0040`）、非就近偶数舍入（`0x6000`）与未屏蔽异常。
2. 将调用方的 `FTZ` 位（`0` 或 `0x8000`）随请求写入 `Slot::reserved` 传给 `Traffic64-40.exe`；AMD64 Worker 通过 `MxcsrScope`（`stmxcsr`/`ldmxcsr`）在完全一致的硬件 `FTZ` 模式下执行 `Batch::solve`、`PendingPool::solve` 和 `lanes`，计算完成后恢复原 `MXCSR`。若 `offer` 与 `take` 期间 `FTZ` 位发生变化，x86 侧自动判定为陈旧结果并丢弃。
3. 在 Rust `batch.rs` 与 x86 `sdk_batch39_test.h` / `sdk_traffic64_test.h` / `sdk_relax_test.h` / `sdk_perf_test.h` 中完整覆盖了 `0x1f80`、`0x9f80`（含次正规数归零边界）、`0x1fc0`（DAZ 拒绝）、`0x9fc0`（FTZ+DAZ 拒绝）、`0x3f80`（非 RN 拒绝）五种模式。

---

## 2. 根因二：`batch39` 在真实城市上的次级静默拒收（单行高速路 / 禁用边）

即便放行 `0x9f80`，原 `sdk_batch39.h` 的 `Input::add` 在扫描整个堆（`0..depth-1`）时对所有堆内道路无条件要求 `!net.oneWay(id) && net.enabled(id) && !(live[id] & 1)`。

在任何真实 SimCity 2013 城市中，**区域高速路与匝道均为单行道（`oneWay == true`）**，混合路网还存在有轨电车/公交专用/已删边。只要当前优先队列中**任意一个非堆顶元素**是单行高速或禁用边，`gather()` 就会整批失败。

**修复方式**：
- 仅当堆顶（`k == 0`）本身为屏障边时直接跳过 `offer`；堆中其余位置的单行/禁用/已删边以 `policy = 0` 的**未覆盖屏障节点**导入 `roads[]`，且禁止任何 `stars[]` 覆盖这些边。
- `batch.rs` 校验所有 `policy == 0` 节点均满足 `graph.starts[idx] == NO_EDGE`，由既有 `Frontier::step_covered` 在屏障节点升至堆顶前精确停机，把前面所有纯双向道路的前缀出队结果按位一致地交回 x86，再由 x86 原生处理剩余预算。

---

## 3. 根因三：137 万次 `remotePage` 跨进程 IPC 拖累性能与加载加速退回分析

### 3.1 为何 `page` 触发了 1,372,749 次 IPC（排队 111 秒换 0.39 秒计算）

40-EA 审计显示 `page` 共投递 **1,372,749 次**，平均计算仅 `0.286 µs`（总计 `392.8 ms`），平均排队却高达 `80.868 µs`（最大 `13.08 ms`，累计跨进程调度等待约 **111 秒**）。原因有两点：
1. `sdk_frontier_batch.h` 的 `FrontierBatch::gather` 每 8 次出队就会对最多 8 个分散路口直接调用 `remotePage()`，在仅 32 槽的共享内存页表里严重抖动，每次未命中都触发 `QueryPerformanceCounter` + `InterlockedExchange` + 内核 `SetEvent`，然后依旧走本地 4 跳遍历（仅 ~15 ns，因为 `net.roads()` 刚被读取、仍在 L1/L2 缓存中）。
2. `sdk_route.h` 线程本地页缓存仅 `pages[8]`（128 条有向边 = 64 条路），在 8K 城市上几乎每次都未命中。

**修复方式**：
- 将 `sdk_route.h` 线程本地缓存扩容至 `recent[1024]`（24 KiB）+ `pages[256]`（64 KiB，缓存 4,096 条有向边 / 2,048 条路），新增无锁 `lookupLocalPage()`。
- `FrontierBatch::gather` 改为先查 `lookupLocalPage()`，未命中直接走本地 4 跳读取，不再从 8-pop 步长内向 Worker 刷 `SetEvent`；保留 `adjacent()` 对 `remotePage()` 的按需访问（兼容 `sdk_traffic64_test.h` 与 `check_ea40_audit.py`）。

### 3.2 为何合入加载加速 PR 后“仍然感觉很卡”

核查 `6657cad1` 与 EA 启动时序发现三个直接原因：
1. **默认加载突发时长被回退到 16 ms**：`6657cad1` 为保持 SCP-107 默认预算，将 `sdk_frame.h` 默认 `burstMs` 改回 `16 ms`，需显式设置环境变量 `OPENSCP_LOAD_BURST_MS=160` 才启用高吞吐流式排空。
2. **`cJobManager::InitWorkers` 在 `Direct3DCreate9` 之前执行**：EA `0x0041a610`（`cApp::Initialize`）在 `0x0041a905` 就完成了工作线程池初始化（默认上限 3 线程），早于图形子系统加载 `d3d9.dll` 触发 `bootstrap()`，因此仅 Hook `0x0046f1c0` 在正常启动中不会再次触发。
   - **原生无 Hook 解决方案**：反汇编 `0x0041a812..0x0041a83f` 确认 EA `SimCity.exe` 原生支持启动参数 **`-jobThreads:8`**（宽字符参数名 `jobThreads` 位于 `0x00cf9ad0`，上限 `0x14 = 20` 线程），可直接由启动器传入，无需热修改运行中的 `cJobManager`。
3. **局内 8K 卡顿本质是运行时模拟 + 渲染，而非加载期**：加载 PR 只优化进城过程；局内期间 5 条热路径因 `MXCSR=0x9f80` 全部失活，外加 137 万次 `remotePage` IPC 净开销，共同导致体感卡顿。

---

## 4. 对“缺工 / 缺顾客 / 满街行人”的逐函数反汇编核查与 A/B 排查方案

我们对照 EA `0x69ebfe4d` 反汇编逐行复核了所有在 40-EA 期间实际运行的 x86 模拟与交通 Hook：
- `sim16`/`sim17`（`0x005e54d0`、`0x005de850`、`0x005d0110`）：仅末 tick 汇总 `totals`、分帧 `period`（`n==0` 传 `rate*dt`，`n>0` 传 `pending-n`）、`Correction` 分带对账均与原版一致。
- `pools32`（`0x0083b630`、`0x007203a0`、`0x00721f40`）：`0x00721f40` 为前置递增 `*cursor` 后取池；常规无修路帧 `routeEpoch()` 不变，不会提前退出；**但若 `Capacity` 期间发生路网 `resize` 导致 `routeEpoch()` 递增，`pools32::run` 会提前取消该轮剩余池，`routes18::frontier` 在 198 行也会提前退出**。
- `destinations35`（`0x007275a0` 与唯一调用方 `0x00729160`）：原版同样每方向仅取首条可达有需求路段；`sdk_destinations.h` 额外做了 `sinks.load` / `directory.owns` / `sinks.accepts` 校验（其中 `game+0x2d8` 经 `0x005d2711` 确认为总槽位上限，而非活跃计数），但在守卫拒绝时静默返回空列表。
- `road_edit::refresh` / `distribute`（`0x007240a0`）与 `routes18`（`0x0089ee20..0x0089f6b3`）：逐指令比对 `demandUpdate`、`relax`（含单行反转与 `0x358637bd` 阈值）、`filter`、`choice`、`unmet` 均与原版一致；同样存在守卫静默返回（`refreshGuardSkip`）不可观测的问题。
- `vehicles30::prepass` / `nextLane`（`0x00734b80`、`0x00720a60`）：8 个返回地址与 EA 镜像对齐，默认启用车道均衡（可通过 `OPENSCP_LANE_BALANCE=0` 关闭）。

**如何 5 分钟内彻底定案“是优化导致还是原版 8K GlassBox 行为”**：
本次同步加入了两项零入侵机制：
1. **运行时 A/B 交通旁路开关**：无需重编 DLL，只需设置 `OPENSCP_TRAFFIC_BYPASS=1`（或在 `OpenSCP-map-runtime.ini` 的 `[runtime]` 写 `trafficBypass=1`），即可让 `pools32`、`routes18`、`destinations35`、`road_edit::refresh`、`city12::neighbors`、`vehicles30` 全部直通原版函数。同一存档跑 10 分钟对比 `SadnessFromNotEnoughWorkers` / `ShoppersNeeded` 即可一锤定音。
2. **全链路量化性能与守卫遥测（`sdk_perf.h` + `probes/runtime/native_map_runtime/analyze_perf_trace.py`）**：见第 5 节。若实机中 `pools_cancel`、`frontier_cancel`、`dest_guard_rej` 或 `refresh_guard_skip` 出现非零异常值，日志将直接定位具体分支。

---

## 5. 新增内置量化性能观测工具使用说明

按 [sdk-observability-20261225.md](sdk-observability-20261225.md) 约束设计：关闭时零分配/零锁/零磁盘 I/O，不记录路径、城市名或账号。

### 5.1 开启方式

在 `OpenSCP-map-runtime.ini` 中加入（或通过环境变量开启）：

```ini
[runtime]
perfLog=1
; 可选：同存档对比原版交通逻辑时开启
; trafficBypass=1
```

等价环境变量：`OPENSCP_PERF_LOG=1`、`OPENSCP_TRAFFIC_BYPASS=1`；加载加速建议同时测试 `OPENSCP_LOAD_BURST_MS=160` 及游戏启动参数 `-jobThreads:8`。

运行后将在 `%LOCALAPPDATA%\OpenSCP\PerfTrace\<pid>-<qpc>-00001.ndjson` 每秒输出一条窗口汇总（8 MiB 自动轮转），并在每次 `ui78` 加载阶段切换（`0->7->6->4->0`）及退出城市时立即落盘。

### 5.2 一键生成瓶颈表与 A/B 对比报告

```bash
# 查看单次运行的 FPS、P95、各子系统 CPU 占比、加载各阶段耗时、真实 x64 接管率与守卫计数
python probes/runtime/native_map_runtime/analyze_perf_trace.py "%LOCALAPPDATA%\OpenSCP\PerfTrace" --audit40 "%LOCALAPPDATA%\OpenSCP\Audit40"

# 同存档 A/B 优化前后对比
python probes/runtime/native_map_runtime/analyze_perf_trace.py --compare baseline.ndjson optimized.ndjson
```

输出覆盖：
- **硬件/环境实测**：`sim_mxcsr`、`main_mxcsr`、`x87_cw`、32 位剩余虚拟地址空间（`va_avail_mb`）、工作集（`ws_mb`）、`job_init_hook_fired` 与 `burst_ms`。
- **加载阶段时间线**：每个 `ui78` 阶段精确毫秒、帧数、I/O 字节、RefPack 解压量与耗时、被节流的 UI tick 数。
- **局内帧耗时瓶颈分解**：FPS、avg/P50/P95/max 帧时、GPU/Present 等待、`sim_frame`、`sim_update`、`pools`、`frontier`、`junction`、`refresh`、`destinations`、`lanes`、`graphics`、`ui`、`web_comp` 各自占单帧毫秒与百分比。
- **真实 x64 寻路接管率**：`adopted_pops / (adopted_pops + local_pops)`，以及 `batch39` 全部拒收原因分布（`mxcsr` / `depth` / `barrier` / `gather` / `slot` / `stale`）与 `remotePage` 命中率。
