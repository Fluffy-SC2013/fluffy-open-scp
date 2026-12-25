# 大存档快速加载（< 5s 确定性进城 / < 1s 视觉首帧）逆向剖析与 OpenSCP 迁移规范

日期：2026-12-12  
适用基线：零售版 `SimCity.exe`（32 位 x86，固定映像基址 `0x00400000`）与 `EAWebKit.dll`、`openscp-sdk`（`sc-save` / 启动器）及 OpenSCP 原生 `d3d9.dll` 运行时代理层。

---

## 执行摘要

在零售版《模拟城市 2013》中，载入一座中后期高密城市（20 万以上人口、密集路网与区域贸易历史）通常需要 **35–55 秒**；若恰逢未同步的区域馈赠或资源交易增量（`SLDelta<box>_1.mfs`），区域切城耗时甚至会翻倍至 **50–80 秒**。社区长期以来普遍猜测进城慢源于“磁盘读取 `.package` 慢”或“D3D9 创建纹理/顶点缓冲慢”。

然而，在 4K（`3840×2160`）21.4 万人口高密大城（`Anaconda Bay`，`box 11`）上完成的 **1 kHz 全墙钟调用栈采样与 26 探针全生命周期计时**推翻了这一直觉：

1. **底层 DBPF 读取、RefPack 解压与 D3D9 建资源合计不到总耗时的 `2.5%`**：
   - 全城进城共触发 `48,730` 次 DBPF 读取（`154.44 MiB` 压缩载荷）、`18,869` 次 RefPack 解压（输出 `355.63 MiB`）以及 `11,889` 次 D3D9 资源创建（`517.25 MiB`）。一旦消除重复打开句柄并将 `RefPack` 换为 32 字节宽 `AVX2` 实现，**上述三项叶子耗时总和仅为 `598.85 ms`（占 44.11 s 未优化进城墙钟的 `1.36%`，其中主线程仅占 `231.15 ms`）**。
   - 即便算上 `221` 栋建筑在 CPU 端实时烘焙 `16×16×16` 3D 环境光遮蔽体纹理（`0x006f8e40`，纯计算仅 `48.2 ms`）与光栅层级写入（`0x00486280`，`103.33 ms`），全部底层资产叶子开销也仅为 **`~0.77–1.08 s`**。
2. **真正吞噬 `97.5%`（`35–50+ s`）进城时间的四大元凶**：
   - **元凶一（`ui78 == 0` 前置解析期）：161 万次逐字节内核 `ReadFile` 与 1,373 万次双层虚表 `ReadUint32`**——非 DBPF 存档/配置流通过无缓冲 `EA::IO::FileStream::Read`（`0x008e9630`）与逐 1 字节循环的 `EA::IO::ReadLine`（`0x008f1640`）发起 **`1,612,823` 次系统调用（平均每次仅读 `3.45 B`）**；同时 `EA::IO::ReadUint32`（`0x008f15a0`）被调用 **`13,732,828` 次**，其中 `1,018` 万次在透传态 `cBufferedStream`（`vt = 0x00d357f4`）上执行双层虚函数跳转仅为了从内存拷 4 字节。
   - **元凶二（`ui78 == 7` 纯 CPU 同步平台期）：270 万次 4 字节微流 `zlib` 调用与 2,688 万次 2D 多边形裁剪**——存档 `.egb`/`.mfs` 反序列化以每次 4 字节的粒度调用 `ZlibDecompressStream`（`vt = 0x00d05c00`，单城触发 **`2,704,696` 次 `inflate()`**）；地块与路网拓扑重建触发 **`26,880,000` 次** Sutherland–Hodgman 2D 多边形/线段裁剪（`0x0051e550` / `0x0051f1d0` / `0x0051f380`），外加每次进城从零细分 `1,210` 个静态道路/路口网格（`~21.8 MB` 顶点）。
   - **元凶三（`ui78 == 6` 3D 资产排空期）：主线程每帧 2 ms 完成泵饥饿（空转 `446` 帧）+ 3 线程工作池上限 + 4 槽异步纹理环**——后台工作池被硬编码为 2013 年的 **3 线程掩码 `0x7`**（`0x0046f1c0`），异步纹理加载环硬编码为 **4 个槽位**（`0x004fb0f0`），而主线程收割资产完成回调的 `App::PumpMainThreadJobs`（`0x00416cd0 -> 0x004704b0`）虽然在队列为空时**立即返回不休眠**（`bReturnWhenEmpty = 1`），却被每帧仅 ~2 ms 的预算卡死，迫使主循环在静态加载遮罩背后空转 **`446` 帧**，并白白执行全套隐藏 HUD JavaScript 与 Cairo 全屏软件光栅化。
   - **元凶四（区域切城静默翻倍）：未同步 `SLDelta<box>_1.mfs` 触发双遍完整加载**——当 `MetaData` 中 `simoleons != simoleonsForFrontEnd`（存在未结算的区域资金馈赠或贸易增量）时，引擎会在第一遍加载至 `ui78 == 4` 后应用增量并跳回 `ui78 == 7` 重跑第二遍 3D 加载（`0 -> 7 -> 6 -> 4 -> 7 -> 6 -> 2 -> 0`）。

围绕上述精确根因，本文给出完整的**三层分级快速进城架构**与**可直接植入 OpenSCP `d3d9.dll`（32 位 x86 钩子）及 `openscp-sdk` 的工程实现规范**：

| 进城层级 | 触发场景 | 核心机制 | 实测耗时（4K `3840×2160`） | 模拟与画面一致性 |
|---|---|---|---|---|
| **Tier 1：协同安全点城市常驻** | 进程内退回主菜单/区域视图后重返原城 | 帧边界且 `CriticalSection` 深度为 0 时协同冻结线程 + 5 路单调时钟偏移补偿（零 `SuspendThread`） | **`36.3 ms` P50 / `50.7 ms` P95**<br>（挂起态仅 `0.15%` 单核 CPU、`0` GPU 提交） | 内存态原位保留，100% 逐位无损 |
| **Tier 2：签名视觉快照（`.vsnap`）+ 后台异步加载** | 冷启动进程或切换至已有快照的大存档 | `QD=4` 流式载入末帧裁剪快照至穿透覆盖层（立即可平移/旋转视角），后台并行跑完模拟反序列化后于首帧 `Present` 原子交接 | 首帧上屏：**`222–305 ms`（页缓存）/ `699–743 ms` P50（`896 ms` P95，无缓冲直读）**<br>交接缝隙：**`10–21 ms`（`0` 黑屏帧）** | 25/25 渲染检查点逐字节一致；交接后由原生模拟完全接管 |
| **Tier 3：纯确定性快速冷/热模拟加载** | 首次打开新存档、存档被外部工具编辑后或无快照兜底 | 八项确定性运行时加速（预读环、`EA::IO` 直通、64 KiB 批量 `zlib`、2D 裁剪 SIMD、250 ms 非阻塞资产泵、16 槽纹理环、UI 节流、带道具重放的 `SC13GC01` 道路几何缓存） | 中大型城（`Clearwater`）：**`4.422 s`**（`< 5 s`）<br>区域邻城（`Jaguar Ridge`）：**`8.50–9.83 s`**<br>21.4 万人口高密城（`Anaconda Bay`）：**`9.92 s`**（较基线 `44.11 s` 加速 **`4.45×`**） | 相同 `sim_tick` 下 6 大语义根（`gm`/`box`/`eco`/`cgameui`/`cwm`/`crm`）**`0` 字节差异** |

> [!IMPORTANT]
> 在第 5 节中，本文同时给出了在 Tier 3 基础上消除剩余 `9.92 s` 平台期的两项收口手段（**主菜单点击期异步 RW4 预热** + **地块/路网只读属性重建阶段并行化**），可将 20 万+ 人口超大存档的**纯确定性无快照加载**同样压入 **`< 5.0 s`**。

---

## 1. 零售版进城门控状态机逆向（`[cGameUI + 0x78]` 与 `G3` 就绪门）

要安全加速存档载入而不引发脚本死锁、模型丢失或黑屏闪烁，必须精确掌握引擎控制“加载遮罩何时关闭、模拟何时开始推进”的唯一硬件门控状态机。

### 1.1 核心全局单例地址与 `[cGameUI + 0x78]` 三位掩码

在零售版 `SimCity.exe`（基址 `0x00400000`）中，进城生命周期由以下全局指针协同驱动：

| 全局地址 | 符号 / 角色 | 关键偏移与进城期语义 |
|---|---|---|
| `0x00fe13b8` | `gGameAppMode` (`SC::cGameAppMode*`) | 非空表示处于城市加载或游玩模式；`Update` 位于 `0x006321f0` |
| `0x00fe13bc` | `gGameUI` (`SC::cGameUI*`) | **`[cGameUI + 0x78]` 为 3-bit 进城门控掩码（`ui78`，取值 `0..7`）**；主虚表 `0x00d278b4`，`IMessageListener` 副虚表 `0x00d278a8` |
| `0x00fd9208` | `gSimMgr` | 进城前置 `.egb` 加载期已非空（此时 `gGameUI` 尚未构造），退回主菜单时清零 |
| `0x00e4ff24` | `gWorldMgr` | 世界与地块管理根 |
| `0x00e4ff48` | `gRegionMgr` | 区域元数据与 `SLDelta` 同步管理根 |
| `0x00e4ff64` | `gTextureMgr` (`cTextureManager*`) | `+0x60` 侵入式纹理表，`+0x74` 活跃纹理计数，`+0xdc` 异步纹理加载环（默认仅 4 槽） |
| `0x00ff2d30` | `gPendingAsyncResourceCount` | 全局未决异步资源原子计数器（`0x00876557` 递增，完成回调 `0x0087648a` 递减） |
| `0x00ff9f94` | `gGeneralAllocator` | 引擎通用堆分配器实例（分配 `0x008e7660`，释放 `0x008e6400`） |

`[cGameUI + 0x78]`（下文简称 `ui78`）由 3 个独立的就绪屏障位组成，**仅当 3 位全部清零（`ui78 == 0`）时，加载界面才会揭除并进入可交互游玩态**：

- **Bit 0 (`0x1`)**：前端 `GlobalUI2.js` 与模拟层初始反序列化握手锁；
- **Bit 1 (`0x2`)**：C++ 3D 渲染器初始图形与 RW4 建筑/地形资源就绪锁（由消息 `0x0ebc778d` 唯一清除）；
- **Bit 2 (`0x4`)**：最终 HUD 就绪与加载幕布揭除锁（清零时发送消息 `0x0ec34770` 并调用 `0x0076c090` 隐藏加载画面）。

### 1.2 状态转移图与逐跳反汇编证据

```mermaid
stateDiagram-v2
    [*] --> PreLoad_0 : 点击继续/进入城市 (gGameAppMode != 0, ui78 == 0)
    PreLoad_0 --> Init_3 : 0x00773745 置位 bit0|bit1 (ui78 = 3)
    Init_3 --> SimSync_7 : 0x00773751 既有存档 [cGameUI+0x10]!=0 置位 bit2 (ui78 = 7)
    SimSync_7 --> AssetDrain_6 : 0x0076f0ce GlobalUI2.js 握手完成，清 bit0 (ui78 = 6)
    AssetDrain_6 --> RevealWait_4 : 0x00774e06 收到 0x0ebc778d (G3 全绿)，清 bit1 (ui78 = 4)
    RevealWait_4 --> Gameplay_0 : 0x0076f07a 清 bit2，广播 0x0ec34770 揭幕 (ui78 = 0)

    RevealWait_4 --> DeltaPass2_7 : 存在未同步 SLDelta<box>_1.mfs (重置 sim_speed = -1)
    DeltaPass2_7 --> DeltaDrain_6 : 增量重放完成，清 bit0 (ui78 = 6)
    DeltaDrain_6 --> DeltaTail_2 : 提前清 bit2 (ui78 = 2)
    DeltaTail_2 --> Gameplay_0 : 第二遍 G3 全绿，清 bit1 揭幕 (ui78 = 0)
```

硬件写断点实测确认的全部状态迁移指令地址如下：

| 状态跃迁 | 写入指令地址 | 所属函数与虚表槽 | 触发条件 |
|---|---|---|---|
| `0 -> 3` | `0x00773745` | `SC::cGameUI::Init` (`0x00773500`) | 构造 `cGameUI` 时无条件置 `bit 0 \| bit 1` |
| `3 -> 7` | `0x00773751` | `SC::cGameUI::Init` (`0x00773500`) | 当 `[cGameUI + 0x10] != 0`（载入既有城市存档）时追加置 `bit 2` |
| `7 -> 6` | `0x0076f0ce` | `SC::cGameUI::vt[+0x168]` (`0x0076f0c0`, vt `0x00d278b4`) | `.egb`/`.mfs` 同步反序列化结束且 `GlobalUI2.js` 完成初始化回调后清除 `bit 0` |
| `6 -> 4`（或 `2 -> 0`） | `0x00774e06` | `SC::cGameUI::HandleMessage` (`0x007746b0`, vt `0x00d278a8[+0x4]`) | **唯一触发源**：收到消息 `0x0ebc778d`（仅在 `SC::cGraphicsGame::Update` `0x0068c1d0` 内 `0x0068c608` 处当 `IsInitialGraphicsReady` 返回 `true` 时发送一次） |
| `4 -> 0`（或 `6 -> 2`） | `0x0076f07a` | `SC::cGameUI::vt[+0x1d4]` (`0x0076f070 -> 0x0076ec20`) | UI 脚本确认可揭幕，清除 `bit 2`；若此时 `ui78 == 0`，`0x0076ec20` 广播 `0x0ec34770` 并调 `0x0076c090` 关闭加载界面 |

### 1.3 `6 -> 4` 图形就绪门 `SC::cGraphicsGame::IsInitialGraphicsReady` (`0x0067f8f0`) 三重判据

主循环每帧由 `SC::cGameAppMode::Update` (`0x006321f0` at `0x00632325`) 调用 `SC::cGraphicsGame::Update` (`0x0068c1d0`)，后者轮询 `0x0067f8f0`（`this = cGraphicsGame*`）。该函数必须**同时通过以下三道子门**才会返回 `al = 1` 并发送 `0x0ebc778d`：

1. **子门 `G3a-1`（全局异步队列归零，`0x0086e530`）**：
   - 检查 `*(uint32_t*)0x00ff2d30 == 0`。只要后台仍有未在主线程完成回调收割的异步资源请求，立即返回 `0`。
2. **子门 `G3a-2`（地形与路网流式分块 5 槽就绪，`0x007fa8a0`）**：
   - 读取子系统 `sub = *(uint32_t*)(cGraphicsGame + 0x1b4)`，遍历分块数组 `[sub + 0x250 .. sub + 0x254]`（每项步长 **`0x258 = 600 B`**）。
   - 对每个活跃分块（`*(int32_t*)(blk + 0x21c) > 0 && *(int32_t*)(blk + 0x220) > 0`），逐一检查 `blk + 0x1d4 + slot * 0x0c`（`slot = 0..4`）共 5 个资源键：通过 `gResourceMgr` (`0x00405cf0`) `vt[+0x28]` 查出资源对象 `res` 后，必须满足 `(*(uint8_t*)(res + 4) & 0x01) != 0`。
3. **子门 `G3b`（全城实体 RW4 模型 `0x1000` 就绪位，`0x0067f90e..0x0067f96e`）**：
   - 遍历实体视觉数组 `[cGraphicsGame + 0x10c .. cGraphicsGame + 0x110]`（每项步长 **`0x128 = 296 B`**）。
   - 对每个首字节非零的活跃槽位 `ep`：若 `o1 = *(uint32_t*)(ep + 0x88)` 非空且 `o2 = *(uint32_t*)(o1 + 0x2c)` 非空，则检查 `(*(uint32_t*)(o2 + 0x04) & 0x1000) != 0`。**大城市进城末期 85% 以上的等待帧都卡在 `G3b` 等待全部建筑 RW4 模型及其依赖纹理完成主线程绑定**。

---

## 2. 1 kHz 墙钟剖析账本：大存档加载时间究竟花在哪里？

在 4K 21.4 万人口大城（`Anaconda Bay`，`box 11`，存档目录含 78 个区域/城市文件共 `19.2 MiB`，活跃纹理 `2,332` 张，程序化静态网格 `2,142` 个 VB）上的全阶段剖析结果如下：

| 阶段 | 状态标志 | 未优化特征与主要热点 | 关键计数指标（单次进城实测） | 对应根治方案 |
|---|---|---|---|---|
| **阶段 0：前置存档与配置扫描** | `gGameAppMode != 0`<br>`ui78 == 0` | `EA::IO::FileStream` 无缓冲微读、`ReadLine` 逐字节系统调用、`cBufferedStream` 双重虚表分发 | 非 DBPF VFS 调用 `3,099,382` 次；内核 `ReadFile` **`1,612,823` 次**（均值 `3.45 B`）；`ReadUint32` **`13,732,828` 次**；4K 加载图 Pixman 软件双线性缩放 `~740 ms` | **§3.1** 512×256 KiB 用户态预读环 + `EA::IO` 虚表内联直通（内核 `ReadFile` 降至 **`166` 次**）+ **§3.6** AVX2 Pixman |
| **阶段 1：同步模拟与几何平台期** | `ui78 == 7`<br>（零磁盘 I/O，主线程 CPU `98.18%`） | `.egb`/`.mfs` 逐 4B 调 `zlib`；路网/地块 2D 多边形裁剪；道路/路口静态几何从零细分 | `inflate` **`2,704,696` 次**（14 条流共 `43.96 MB`）；2D 裁剪三核 **`26,880,000` 次**；`GenerateGeometry` `1,210` 次（`868` 路段 + `342` 路口，`21.8 MB`） | **§3.2** 64 KiB 批处理 `zlib`（`inflate` 降至 **`742` 次**）+ **§3.3** 原生 2D 裁剪核 + **§3.7** `SC13GC01` 几何缓存 |
| **阶段 2：3D 资产流式排空期** | `ui78 == 6`（及双遍切城 `ui78 == 2`） | 主线程 `0x00416cd0` 每帧 2 ms 限流空转 `446` 帧；3 worker 线程池；4 槽异步纹理环；遮罩下每帧跑 UI/Cairo 与 `Present` | 主循环空转 **`446` 帧**；加载期 TTL 误淘汰 `262–383` 张刚载入纹理；`G3b` 排队等 4 槽纹理环 | **§3.4** 12 worker 解锁 + `250 ms` 非阻塞主线程泵（帧数压至 **`49 -> 23` 帧**）+ **§3.5** 16 槽纹理环 + **§3.6** 隐藏 UI 节流 |
| **阶段 3：揭幕收尾** | `ui78 == 4 -> 0` | `GlobalUI2.js` HUD 挂载与首帧完整场景光栅化提交 | `~10–25` 帧（须保持 JS 不被节流以迅速清零 Bit 2） | 严禁在 `ui78 == 4` 节流 JS；配合 **§4.1** `.vsnap` 首帧 `Present` 零黑屏交接 |

---

## 3. 八项确定性加速机制详解（可直接移植至 OpenSCP x86 运行时）

以下八项机制**完全不改动任何模拟计算规则**，经相同 `sim_tick` 下全量 `.data + .bss`（`0x00ddc000..0x01045000`，`2,527,232 B`）与 6 大核心语义根（`gm`, `box`, `eco`, `cgameui`, `cwm`, `crm`）快照比对，**语义根差异恒为 `0`**。

### 3.1 非 DBPF 磁盘流用户态预读缓存与 `EA::IO` 直通快路径

#### 二进制结构与虚表指纹
零售版 `SimCity.exe` 中的 `EA::IO` 体系具有完全固定的虚表地址与成员偏移：

1. **`EA::IO::FileStream`（共 4 个派生虚表：`0x00d2f418`、`0x00d2f840`、`0x00d315a8`、`0x00d3c7f0`）**：
   - `[this + 0x04]`：Win32 文件句柄 `HANDLE`（未打开为 `0xFFFFFFFF`）；
   - `[this + 0x224]`：`uint32_t mLastError`；
   - 虚槽：`+0x24 = 0x008e9510` (`GetPosition`, `__thiscall(posType)`, `ret 4`)、`+0x28 = 0x008e95a0` (`SetPosition`, `__thiscall(off, posType)`, `ret 8`)、`+0x30 = 0x008e9630` (`Read`, `__thiscall(dst, cnt)`, `ret 8`)、`+0x38 = 0x008e9680` (`Write`, `ret 8`)。
2. **`EA::IO::MemoryStream`（共 2 个虚表：`0x00d2cf44`、`0x00d3c840`，其 `+0x30` 均为 `0x00920a10`）**：
   - `blk = *(uint32_t*)(this + 0x04)` → 数据基址 `base = *(uint32_t*)(blk + 0x08)`；
   - `size = *(uint32_t*)(this + 0x14)`，`pos = *(uint32_t*)(this + 0x1c)`。
3. **`cBufferedStream`（唯一虚表 `0x00d357f4`，`+0x30 = 0x0092b8b0`）**：
   - 合法性前置：`*(uint32_t*)(this - 0x04) != 0`，状态字节 `mState = *(uint8_t*)(this + 0x54)`；
   - 当 **`mState == 3`（占进城 `ReadUint32` 调用的 `74.1%`！）** 时，`0x0092b240` 为空操作，`0x0092b911` 直接尾调内嵌于 **`inner = this + 0x0c`** 处的 `EA::IO::MemoryStream`；
   - 当 **`mState == 0`** 时，从 `win_ptr = *(uint32_t*)(this + 0x04)` 处的 `0x200`（512 B）滑窗读取（窗口文件偏移 `win_off = *(uint32_t*)(this + 0x08)`，当前游标 `pos = *(uint32_t*)(this + 0x4c)`，有效上界 `end = *(uint32_t*)(this + 0x50)`）。

#### 钩子实现规范
- **512 槽 × 256 KiB 一致性预读缓存（总内存固定 `128 MiB`）**：
  - 为普通磁盘文件句柄维护 512 个 256 KiB 预读槽（每槽独立 `SRWLOCK` + 线程局部 `TLS` 热槽索引缓存），通过 `GetFileInformationByHandle` 记录 `(dwVolumeSerialNumber, nFileIndexHigh, nFileIndexLow)`。
  - 任意句柄发生 `WriteFile`、`SetEndOfFile`、`FlushFileBuffers`、`DuplicateHandle`、带 `OVERLAPPED` 的读写或同路径重新以写模式 `CreateFile` 时，按 `(VolumeSerial, FileIndex)` 精确失效同一物理文件的所有预读槽（保证多句柄读写存档 100% 字节一致）。
- **四处 `EA::IO` 热函数直通替换**：
  1. **`EA::IO::ReadLine` (`0x008f1640`, `__cdecl(IStream*, char* dst, size_t cap)`)**：识别 `FileStream` 虚表后直接在 256 KiB 预读槽上用 `memchr` 查找 `'\n'` 整行拷贝，彻底消灭原版 `0x00950d00 -> 0x00959080 -> 0x008f1640` 逐 1 字节调 `ReadFile` 的灾难路径。
  2. **`EA::IO::ReadUint32` (`0x008f15a0`, `__cdecl(IStream*, uint32_t* out, Endian endian)`)**：对 `cBufferedStream` (`0x00d357f4`, `mState ∈ {0, 3}`)、`MemoryStream` (`0x00d2cf44`/`0x00d3c840`)、`FileStream` 及下节的 `ZlibDecompressStream` (`0x00d05c00`) 直接在钩子内读取 4 字节并按 `endian != 1` 执行 `_byteswap_ulong`，省去 `1,373` 万次双层虚表调用。
  3. **`EA::IO::WriteUint32` (`0x008f18e0`, `__cdecl(IStream*, const uint32_t* src, size_t count, Endian endian)`)**：原版在 `endian == 1`（小端）时已单次批量写出，但在 **`endian != 1`（大端存档块）时逐个 `uint32_t` 循环调虚函数 `IStream::Write(&tmp, 4)`（耗费 ~700 ms）**。改为在栈上开 `256 × 4 = 1024 B` 临时缓冲批量 `_byteswap_ulong` 后分块调 `vt[+0x38]`，虚调用次数降低 `256×`。
- **实测效果**：单次大城进城的内核 `ReadFile` 系统调用从 **`1,612,823` 次降至 `166` 次（降幅 `9,715×`，仅剩 `0.0103%`）**；开启影子双句柄逐字节比对跑完完整进退城与存盘流程，失配字节数为 **`0`**。

---

### 3.2 `ZlibDecompressStream` / `ZlibCompressStream` 64 KiB 批处理

#### 根因与钩子点
存档 `.egb` 与 `.mfs` 流由两套流包装器处理：
- **解压流 `ZlibDecompressStream`（虚表 `0x00d05c00`）**：构造/初始化/读取/关闭/析构位于 `0x00503910`、`0x00503a10` (`Read`)、`0x00503ac0` (`Close`)、`0x00503cc0`、`0x00503d60`、`0x00503900`；
- **压缩流 `ZlibCompressStream`（虚表 `0x00d05c50`）**：位于 `0x00503bc0`、`0x00503570`、`0x005036a0` (`Write`)、`0x00503830`、`0x00503740` (`Flush/Close`)、`0x00503c40`、`0x00503d40`、`0x00503c30`（压缩策略固定为 **`Z_FILTERED`**，基于 `zlib 1.2.5.f-ea`）。

零售版上层序列化器每次仅请求 4 字节（`ReadUint32` / `WriteUint32`），导致单城进城调用 **`2,704,696` 次 `inflate()`**（三城测试集累计 `5,522,526` 次 `inflate` 与 `8,089,494` 次 `deflate`），每次进出 `zlib` 状态机仅产出 4 字节。

#### 实现要点
- 为每个活跃 `ZlibDecompressStream` 实例挂载宿主侧 **64 KiB 压缩输入缓冲 + 64 KiB 解压输出滑窗**；当 `EA::IO::ReadUint32` (`0x008f15a0`) 检测到 `vt == 0x00d05c00` 且输出滑窗剩余 `>= 4 B` 时，直接一次指针解引用 + 游标 `+4` 返回。
- 对 `ZlibCompressStream` 同样配置 64 KiB 输入聚合缓冲与 64 KiB 输出刷写缓冲，保持 `Z_FILTERED` 参数，并在 `Close`/析构前（注意拦截类内直调析构路径 `0x00503cc0/d60/900 -> 0x00503ac0` 与 `0x00503c40/d40/c30 -> 0x00503740`）精确排空刷写。
- **实测效果**：`inflate` 调用次数从 `5,522,526` 降至 **`1,713` 次（减少 `3,224×`）**，底层流读取从 `1,106` 次降至 `182` 次；`deflate` 从 `8,089,494` 降至 **`525` 次（减少 `15,408×`）**，压缩/解压产物与原版逐字节 `100%` 一致，单城进城削减 **`0.6–2.3 s`**。

---

### 3.3 2D 多边形与线段裁剪三热点内核原生化

`ui78 == 7` 同步平台期排名第一的纯算术热点并非物理或寻路，而是地块、分区与道路包络重建高频调用的三个 2D 几何裁剪函数（单次大城加载调用 **`26,880,000` 次**，独占 CPU 占比逾 `20%`）：

1. **`0x0051e550`**（内含无外部直接引用的中段块 `0x0051e570`）：2D 线段/半平面侧向测试与裁剪辅助核；
2. **`0x0051f1d0`**（内含中段块 `0x0051f1f0`）：Sutherland–Hodgman 2D 多边形逐边裁剪主循环；
3. **`0x0051f380`**：边交点插值算术核。

#### 浮点确定性约束
- 进城期引擎运行在 `MXCSR` 开启 **`FTZ`（Flush-To-Zero，约 90.9% 采样时刻 `FTZ = 1`）** 模式下。
- 用现代编译器（MSVC `/O2 /arch:AVX2 /fp:precise` 或 Clang/GCC `-O3 -march=x86-64-v3 -fno-fast-math -ffp-contract=off`，**严禁开启 FMA 融合乘加**以免改变单精度中间舍入）重写上述 3 个函数并直接 detour 替换，且在交点核 `0x0051f380` 中保持与 x86 `addss`/`mulss`/`ucomiss` 相同的操作数顺序（匹配首操作数 NaN 传播语义）。
- **实测效果**：经 `48,880,000` 次实时影子双跑逐位校验 **`0` bit 误差**，大城 `ui78 == 7` 阶段直接缩短 **`1.4–2.3 s`**。

---

### 3.4 工作线程池扩容与主线程非阻塞资产泵饥饿根治（立减 `4–6+ s`）

这是整个进城管线中**投入产出比最高、代码量最小**的一项修复。

#### 根因剖析
1. **3 线程历史限制（`0x0046f1c0`）**：引擎初始化 `cJobManager` 后台工作线程池时传入亲和/数量掩码 `0x7`（仅创建 **3 个后台 worker**）。在现代多核 CPU 上将其改为 `0xFFF`（12 个后台 worker，或按 `min(12, physical_cores)` 自适应）即可让后台 `RefPack` 解压与 `RW4` 解析吞吐翻 3–4 倍。
2. **主线程完成回调每帧 2 ms 饥饿（`0x00416cd0 -> 0x004704b0`）**：
   - 后台 worker 解压完 RW4 网格与光栅后，D3D9 资源绑定与就绪标志（如 `G3b` 的 `mFlags |= 0x1000` 及 `0x00ff2d30` 递减）必须投递回主线程完成队列，由 `App` 单例（虚表 **`0x00cf9730`** 或派生虚表 **`0x00cf97b4`**）槽位 `+0xd0` 即 **`0x00416cd0`**（`__thiscall(uint32_t budget_ms)`, `ret 4`）排空。
   - **关键反汇编证据**：在 `0x00416cfb` 调用底层 `0x004704b0` 时，传入的第 4 参数为 **`arg4 = 1`（`bReturnWhenEmpty = 1`）**——对应 `0x0047043d: cmp byte ptr [esp+0x34], 0; jne 0x00470496`。这意味着：**当主线程任务队列排空时，该函数会立即返回，绝不会睡眠等待 `budget_ms`！**
   - 零售版在主循环中仅给它极小的单帧时间片（~2 ms），导致主线程每处理几个资产就退出去跑一整轮 UI 更新与 60 Hz `Present` 等待，生生把几百毫秒的队列排空拖成了 **`446` 帧（`6.6–9.2 s`）**！

#### 三点联动钩子规范
1. **放宽 `0x00416cd0` 加载期排空预算**：当检测到主线程处于 **`ui78 == 6 || ui78 == 2`**（即 JS 初始握手已结束、纯等 3D 资产过 `G3` 门）且栈参 `orig_ms < 250` 时，将栈参 `[esp + 4]` 覆写为 **`250`（ms）**（注意同时识别 `App` 虚表 `0x00cf9730` 与 `0x00cf97b4`）。
2. **`cHDGraphicsManager::Update` (`0x0045bf60`, `__thiscall(float dt, float budget_sec)`, `ret 8`) 突发收割循环**：
   - 在 `ui78 ∈ {6, 2}` 期间，将 `[esp + 8]` 预算提升至 `0.050f`（`0x3d4ccccd`），并在原函数返回后围绕 `rw4_streamer = *(uint32_t*)(this + 0x1c) + 0xdc`（当 `[st + 0x4c] != [st + 0x5c]` 或 4 个槽 `[st + 0x04/0x14/0x24/0x34]` 非零时表示有在途流式任务）循环交替调用 `0x00416cd0(app, 250)` 与 `DrainAsyncLoadRing` (`0x004fb0f0`)，单帧上限 `160 ms`（连续空转时 `SwitchToThread()` / `Sleep(1)` 让出时间片给后台 worker），循环结束后统一刷写一次纹理流管理器 `[this + 0x24]->vt[+0x14](35)`、材质管理器 `[this + 0x20]->vt[+0x1c]()` 与图形世界管理器 `[this + 0x28]->vt[+0x40](dt, 0.050f)`。
3. **`cCityView::UpdateLots` (`0x00681ac0`, `ret 8`) 首帧提前激活地块流式排队**：
   - 在进城期（`ui78 >= 1 && ui78 <= 7`）首次进入 `0x00681ac0` 时，临时将 `*(uint8_t*)(cCityView + 0x83c) = 1` 执行一轮后恢复原值，使全部活跃地块在 `ui78 == 7` 第一帧就向后台 12 个 worker 投递 RW4 解压任务，实现模拟反序列化与资产解压流水线重叠。
- **实测效果**：仅合入上述非阻塞排空与流优化，大城 `ui78 == 6` 阶段即从 **`446` 帧暴降至 `49` 帧（减少 `89.0%` 空转帧，直接削减 `4.05–4.33 s`）**。

---

### 3.5 异步纹理加载环 `4 -> 16` 槽扩容（`cTextureManager + 0xdc`）

即便解锁了 12 个后台 worker 并放开了主线程完成泵，`cTextureManager`（`*(0x00e4ff64)`）偏移 `+0xdc` 处的 `cAsyncTextureRing` 内部仅内联了 **4 个 16 字节槽位**（`ring + 0x04 .. 0x43`，`DrainAsyncLoadRing` `0x004fb0f0` 硬编码 `mov ebx, 4`），导致同一时刻最多只有 4 张纹理在后台解码，成为 `G3b` 最后 ~50 帧的并发瓶颈。

#### 安全扩容规范（不破坏原结构体尺寸）
- 保持 `cTextureManager` 原对象内存布局不变，通过引擎原生 `GeneralAllocator`（实例 `*(0x00ff9f94)`，分配 `0x008e7660`，释放 `0x008e6400`）在堆上额外分配 `(16 - 4) * 16 = 192 B` 溢出槽数组（实测 16 槽与 12 worker 最匹配；32 槽无额外收益）。
- **必须完整接管全部 6 个访问该环的函数**，确保零悬垂请求：
  1. `0x004fb0f0` (`DrainAsyncLoadRing`)：遍历全部 16 槽回收已完成项并调用 `SubmitSlot` (`0x004faf50`) 喂入新项；**若 `0x004faf50` 对非空队头返回 `0`（`cJobManager` 队列暂满），必须立即停止本轮提交且不得弹出待提交队头**；
  2. `0x004fbf80` (`ForceLoadTexture`)：同步等待时必须一并扫描扩展槽 `[4..15]`；
  3. `0x004fa7a0` (`CancelAll`)：取消扩展槽 `[4..15]`；
  4. `0x004fa730` (`~cAsyncTextureRing`) 与类内直调方 `0x004fa910` (`~cTextureManager`)：析构前排空并调 `0x008e6400` 释放扩展数组；
  5. `0x004fa260` (`HasPendingAsyncLoads`, 虚表 `0x00d058e8`)：若任一扩展槽非空则同样返回 `1`。
- **实测效果**：将 `G3b` 实体等待帧再砍掉 **`25%–28%`**（大城 `ui78 == 6` 进一步压至 **`23–35` 帧**，中型城该段仅剩 **`0.30 s`**）。

---

### 3.6 加载遮罩期隐藏 UI / Cairo 节流、Pixman AVX2 加速与纹理 TTL 保护

1. **隐藏 HUD 与加载遮罩节流（`cSCUIManager::Update` `0x00a3ee00` / `cSCUIView::Update` `0x00a369b0`）**：
   - 在 `ui78 == 6 || ui78 == 2` 且无紧急输入/待决委托队列为空时，加载画面仅有一个缓慢旋转的静态指示器，但原版每帧执行完整 JavaScript 定时器与隐藏 HUD（`*(uint8_t*)(cSCUIView + 0x118) == 0`）的 Cairo CPU 全屏光栅化，白白消耗 `~2.2 s` 主线程时间。
   - **安全铁律**：**仅允许在 `ui78 == 6` 或 `ui78 == 2`（即 `(ui78 & 1) == 0 && ui78 != 4`）时将加载界面 UI 刷新节流至 `0.25–1 Hz` 并推迟隐藏 HUD 的 Cairo 重绘**。在 `ui78 == 7`（等待 JS 清零 Bit 0）与 `ui78 == 4`（等待 JS 清零 Bit 2 揭幕）期间**绝对不可节流 JS**，否则会人为拖慢 `7 -> 6` 与 `4 -> 0` 握手！
   - 注意：节流判定检查主视图纹理指针时，若 `[main_view + 0x18]` 为 `0`，应回退检查 `[main_view + 0x14]`，避免因纹理槽切换导致节流条件意外失效。
2. **4K 加载背景图 Pixman 双线性缩放 AVX2 化**：
   - `ui78 == 0` 首秒排名第二的单一函数热点是 `EAWebKit.dll` 内部 Pixman 的 `bits_image_fetch_bilinear_affine_pad_a8r8g8b8`（4K 下单次软件缩放加载背景图耗费 **`740–918 ms`**）。将其替换为逐位精确的 `AVX2` 双线性核可直接省下 **`~0.6 s`**。
3. **加载期纹理 TTL 防误淘汰（`cTextureManager::Update` `0x004fb4a0`）**：
   - 原版纹理默认生存期极短（`mDefaultTTL = 10`，增量扫描约每 ~100 帧一轮）。在未加速的 `446` 帧加载期内，刚解码上传的 `262–383` 张建筑纹理还没等到进城揭幕就被 `EvictEntry`（返回点 `0x004fb5b2`）提前驱逐，导致进城首分钟移动镜头时触发**同步阻塞重载**！将 `ui78 == 6` 压缩至 `< 50` 帧并在 `ui78 ∈ {6, 2}` 期间暂停 TTL 递减即可彻底根除。

---

### 3.7 程序化静态道路与路口几何缓存（`SC13GC01`）——及两处致命陷阱

#### 为什么不能开启或复用 EA 原版 `GraphicsCache.package`？（致命陷阱 A）

> [!CAUTION]
> **严禁开启、读取、写入或试图修复性复用游戏目录/用户目录下的 `SimCityUserData\GraphicsCache.package`！**
>
> 逆向与真机内存审计证实该文件存在严重的**原版序列化截断与堆越界读（OOB Read）双重 Bug**：
> 1. **写截断（`0x00500780`）**：进城时引擎为每栋建筑在 CPU 烘焙 `16×16×16` `A8R8G8B8` 3D AO 体纹理（`flags = 0x2008`，`group = (g & 0xffffe5ff) | 0xe500`），随后经 `cTextureManager::vf[17]` (`0x004f90b0`) -> `cRasterV2::WriteResource` (`0x00500610`) 写入 `GraphicsCache.package`（DBBF v2.0）。但在 **`0x00500780`** 处，原版代码误调了 2D 单切片大小函数 `rw::Raster::GetLevelByteSize` (`0x00485ff0`)，**漏乘了 `volume_depth`（`*(uint16_t*)(Raster + 0x06) == 16`）**，导致包内 100% 的体纹理条目仅落盘了 `z = 0` 单层切片（`1,024 B` 载荷 / `1,052 B` 记录，丢失 `z = 1..15` 共 `93.75%` 数据）！
> 2. **读越界（`0x00500140 -> 0x0048634c`）**：读回路径 `0x00500140` 未校验 `mip_size == slicePitch * depth`，仅分配 `1,024 B` 堆块，随后 `0x004fd860 -> 0x00486280` 检测到 `flags & 0x2000`（体纹理）并在 **`0x0048634c`** 按完整 `16 × 1,024 = 16,384 B` 执行 `memcpy`，直接越过堆块尾部狂读 **15 KiB 垃圾堆内存**，轻则造成全城建筑阴影花屏，重则触发访问违例崩溃！
>
> 此外，CPU 烘焙 221 栋建筑 3D AO 纯计算仅占 **`48.2 ms`**，完全不是进城瓶颈；甚至可在 `0x004f90b0` 处对 `flags & 0x2000` 体纹理直接短路跳过 `SaveToDB`（再省 `24.5 ms` 并避免污染磁盘）。

#### 真正值得缓存的程序化几何目标
实测 `cGraphicsPathPart::Rebuild` (`0x0080ac70`, `~481 ms`) 中 **94.8%** 的 CPU 时间集中在两个**虚函数**上（虚表调用 `call [edx + 0x0c]`，天然无同编译单元直调绕过风险）：
- **`cGraphicsPath::GenerateGeometry` (`0x008076d0`)**：大城约 `868` 次调用，生成道路/铁轨/大道/桥梁/隧道的 56 B 顶点流、16-bit 索引流、最多 5 组 `MeshGroup_0x58` 以及挂载道具表 `attached_props`；
- **`cPathIntersection::GenerateGeometry` (`0x00809bb0`)**：大城约 `342` 次调用，生成交叉路口几何。

#### 跳过 `0x008076d0` 必须重放的唯一外部副作用（致命陷阱 B）

> [!WARNING]
> 若命中磁盘几何缓存时仅恢复 `cGraphicsPath` 的顶点/索引数组而直接返回，会导致**全城磁悬浮桥墩、高架支柱与路灯模型全部消失**（实测活跃纹理数从 `2,332` 跌至 `2,299`）！
>
> **精确根因与修复契约**：
> - 对 `0x008076d0 -> 0x0087e620 -> 0x0087cca0` 全调用链反汇编确认，除输出成员变量外，它有且仅有**一处外部状态副作用**（`0x00809bb0` 则完全无外部副作用）：在 **`0x0087ceb6`** 处调用 **`cPropManager::FindOrRegisterProp(net + 0x90, const cResourceKey*)` (`0x007815c0`, `__thiscall`, `ret 4`)**。
> - 该调用把道路附属道具模型懒加载注册进 `PropTable`（`pm + 0x04`，步长 `0x260`），并在 `pm + 0x14 .. pm + 0x18` 维护按 `(group_id, instance_id)` 升序排列的 16 字节 `vector_map`（`{uint32_t instance_id, uint32_t group_id, int32_t prop_idx, uint32_t pad}`，二分查找位于 `0x009da7f9`）。若未注册，后续 `0x00803050` 在 `0x008030fe: je 0x008034b3` 处会因查不到 `prop_idx` 直接丢弃全部支柱与路灯！
> - **重放方法**：序列化每项 `attached_props[i]`（位于 `cGraphicsPath + 0x314`，步长 `0x5c`）时，在 `pm + 0x14..0x18` 反查其 `prop_idx` 对应的 `(instance_id, group_id)`（每项仅增 `8 B`）一并落盘；缓存命中恢复时，先二分查找 `pm + 0x14..0x18`，若未命中（整座 21 万人口大城仅约 **33 个唯一道路道具键**，总耗时仅 **`6.2 ms`**），立即调用 `0x007815c0(pm, &key)` 并将返回的实时 `prop_idx` 写回 `attached_props[i] + 0x00`。如此即可实现 **100% 像素级与纹理表多重集完全等价**。

#### `SC13GC01` 序列化字段与三层失效保护
1. **捕获输出字段**：
   - 公共基类（`cPathIntersection` & `cGraphicsPath`）：`cpu_verts` (`+0x10`, 56 B/vert)、`cpu_indices` (`+0x20`, 2 B/idx)、`eastl::fixed_vector<MeshGroup_0x58, 5>` (`+0x30`, 内联缓冲起于 `+0x44`, `+0x40` 哨兵为 `0`)；
   - `cGraphicsPath` 专有：`attached_props` (`+0x314`, 步长 `0x5c`, 内含 `+0x18/+0x28/+0x38/+0x48` 四个扁平 POD `eastl::vector` + 前置 `(instance_id, group_id)`)、`vec3cc` (`+0x3cc`)、`vec3dc` (`+0x3dc`)、`tail_3b3` (`+0x3b3..0x3c8`, 22 B)、`flag_3ec` (`+0x3ec`, 1 B)。
   - **规范化清零 4 处 C++ 未初始化对齐填充字节**（消除跨运行栈/堆残留噪声）：① `tail_3b3` 中 `+0x3bd..0x3bf`（3 B）；② `MeshGroup_0x58[+0x56..0x57]`（2 B）；③ `cPathIntersection` 封顶组（`+0x54 != 0`）的 `MeshGroup_0x58[+0x48..0x4b]`（4 B，`0x0080a580` 仅读 `+0x0c..0x47`）；④ `AttachedProp_0x5c[+0x06..0x07]`（2 B）及其 `vec1`（`+0x28`, 步长 `0x88`）的 `[+0x81..0x83]`（3 B）。
2. **三层绝对安全失效契约**：
   - **第 1 层（存档目录全文件 SHA-256 指纹）**：进城前对 `%USERPROFILE%\Documents\SimCity\Games`（及便携重定向目录，显式跳过任何匹配 `graphicscache` 的文件名）按相对路径排序计算全文件 SHA-256（硬件 SHA-NI 处理 78 个文件 / `19.2 MiB` 仅耗 **`21–28 ms`**），与 `(box_idx, load_sim_tick)` 共同构成文件头校验键；外部编辑器（如 `openscp-sdk::save`）修改任意 1 字节即自动失效重算。
   - **第 2 层（游玩态实时编辑 100% 旁路）**：一旦 `ui78 == 0`（进入可交互游玩态）或当前 `sim_tick != load_sim_tick`，钩子立即 100% 透传回原生 `GenerateGeometry`，确保玩家修路、升级、架桥、拆路绝不命中静态缓存。
   - **第 3 层（原子写与损坏自愈）**：缓存存放于独立私有目录（绝不污染游戏安装目录或存档目录），经 `.tmp` + `MoveFileExA(MOVEFILE_REPLACE_EXISTING)` 原子落盘，带头部/载荷双 SHA-256 与边界检查；任一校验失败立即释放半成品并无缝回退实时生成。

---

### 3.8 DBPF v3.0 枚举规律、AVX2 `RefPack` 解压与 32 位 WOW64 地址空间约束

#### 7 大非音频 `.package` 普查事实
对原版全部 7 个非音频核心包（`SimCity_App`、`SimCity_DLC0`、`SimCity_Game`、`SimCity_Graphics`、`SimCity_RegionTerrain0`、`SimCity_RegionTerrain1`、`SimCityDataEP1`）的全量校验确认：
- 全部采用 **DBPF v3.0（索引 v0.3，`flags = 0x4`，索引项固定 `28 B`）**，合计 **`48,081` 个条目**（磁盘压缩态 `1.57 GiB` → 解压态 `3.53 GiB`）；
- 压缩算法**仅有 2 种**：EA `RefPack`（压缩标志 `0xFFFF`，共 `38,564` 条，其中短头 `0x10FB` `35,694` 条、长头 `0x50FB` `2,870` 条）与未压缩直存（`0x0000`，`9,517` 条），**零加密、零未知变体**。
- 将 `RefPack` 解压函数（零售版 `0x0094bef0` / `0x0094c610`）替换为 `AVX2` 实现：当 LZ77 回溯距离 `dist >= 32` 时直接以 32 字节 `_mm256_loadu_si256` / `_mm256_storeu_si256` 批量复制匹配串，`dist == 1` 时直接调 `memset`，117+ 抽检与全包 `48,081` 条目解压 **0 字节误差**，大城 `355.63 MiB` 解压在后台线程仅耗时 **`306.7 ms`**。

#### OpenSCP 原生 32 位 `SimCity.exe` 的 4 GB 虚拟地址空间（VA）铁律

> [!IMPORTANT]
> 在 64 位宿主进程中可以将 `1.57 GiB` `.package` 直接 `MapViewOfFile` 到 `> 4 GB` 高地址空间；但在 **OpenSCP 注入的原生 32 位 `SimCity.exe`（WOW64 `LARGEADDRESSAWARE` 上限 `4.0 GiB`）** 中，8K / 16K 扩城地形 + D3D9 `D3DPOOL_MANAGED` 镜像已占用 `2.5–3.2 GiB` 虚拟地址空间！
>
> **32 位进程内存预算规范**：
> 1. **禁止整包常驻 `MapViewOfFile`**：不要把 `1.57 GiB` `.package` 永久映射进 32 位用户地址空间，否则在 8K/16K 大地图上极易引发 `E_OUTOFMEMORY`。
> 2. **零常驻 VA 的 `OVERLAPPED` 偏移直读 + 有界滑窗**：DBPF 启动期仅在内存中保留解析后的紧凑 TGI 哈希索引表（`48,081 × 28 B ≈ 1.3 MiB`）；读取资源块时使用带显式文件偏移的 `ReadFile(hPkg, dst, len, &nr, &overlapped)` 直接从 **Windows 64 位内核文件系统页缓存（System Standby/File Cache，利用宿主 16–64 GB 物理内存，占用 32 位进程 `0 B` 虚拟地址！）** 零寻道拷贝，配合 §3.1 固定 `128 MiB`（`512 × 256 KiB`）非 DBPF 流预读池。
> 3. **进城揭幕即释放临时缓冲**：`SC13GC01` 几何缓存与下述 `.vsnap` 快照缓冲在 `ui78` 进入 `0`（游玩态）时立即 `VirtualFree` / `UnmapViewOfFile`，确保游玩稳态 **32 位 VA 额外开销严格为 `0 MiB`**。

---

## 4. 迈入亚秒级（< 1 s）与毫秒级（< 0.1 s）：多级瞬时进城架构

对于 20 万+ 人口大城，即使完成了第 3 节的全部确定性优化，首次从压缩存档完整重建模拟世界与 GPU 资源仍需数秒。结合玩家真实游玩路径（“刚退回主菜单又点回城市”或“昨天存盘退出、今天点继续游戏”），叠加以下两层非侵入式架构即可将体感进城时间压入 **0.04 秒 – 0.75 秒**。

```mermaid
flowchart TD
    Click["玩家点击「继续 / 进入城市」"] --> CheckTier1{"进程内该城是否处于\n协同安全点挂起态?"}
    CheckTier1 -- "是 (Tier 1)" --> Resume1["补偿 5 路单调时钟偏移\n唤醒模拟与工作线程"]
    Resume1 --> Play1["36.3 ms P50 (50.7 ms P95)\n瞬时恢复可交互游玩"]

    CheckTier1 -- "否" --> CheckTier2{"本地是否存在与当前存档\nSHA-256 匹配的签名快照?"}
    CheckTier2 -- "是 (Tier 2)" --> StreamSnap["QD=4 异步流式载入末帧快照\n渲染至穿透式覆盖层窗口"]
    StreamSnap --> VisualReady["222 ms (页缓存) / 743 ms (冷读)\n4K 城市首帧上屏 + 开放受限平移/旋转视角"]
    VisualReady --> BgLoad["后台并行执行 Tier 3 确定性快速加载\n(ui78: 0 -> 7 -> 6 -> 4 -> 0)"]
    BgLoad --> Handover["live 首帧 Present() 触发\n10–21 ms 零黑屏原子卸载覆盖层"]

    CheckTier2 -- "否 / 存档已变更 (Tier 3)" --> FastLoad["直接执行 Tier 3 确定性快速加载\n(Clearwater 4.42 s / 大城 4.9–9.9 s)"]
    FastLoad --> Play3["100% 原生模拟状态进入游戏"]
```

### 4.1 Tier 2：签名视觉快照（`.vsnap`）亚秒级首帧与零黑屏无缝交接

1. **退出城市时零阻塞捕获**：
   - 在玩家保存退出城市的最后一帧，捕获当前帧活跃渲染资源与相机参数，后台工作线程异步计算 SHA-256 签名并落盘（主线程同步阻塞 **`0.0 ms`**，后台签名写盘约 `199 ms`）。
   - **着色器采样器感知活性裁剪（单帧体积立减 `~493 MB`）**：静态扫描活跃着色器的纹理采样掩码，自动剔除首用前即被整张 `Clear(D3DCLEAR_TARGET)` 或全表面 `StretchRect` 覆盖的渲染目标初始字节与整帧未读死纹理；全零缓冲仅记 `ZERO_FILL` 标志；BC1/BC2/BC3（DXT1/3/5）压缩纹理保持原始压缩态免解压直存；按 `4096 B` 扇区对齐。4K 分辨率下单座大城完整可重放帧快照仅为 **`288–442 MiB`**（若仅采用轻量级全景深度重投影覆盖层模式，更可压缩至 **`15–40 MiB`**）。
2. **亚秒级流式首帧与受限交互相机**：
   - 玩家点击进城按钮瞬间，校验快照绑定的存档目录 SHA-256 指纹；校验通过即以队列深度 `QD = 4` 流式读取并呈现在覆盖于主窗口之上的无焦点穿透层（`WS_EX_TRANSPARENT | WS_EX_NOACTIVATE`）中。
   - **实测首帧时间（含进程/设备初始化至 4K 画面上屏）**：命中系统页缓存时 **P50 = `222–304.6 ms`（P95 = `323.6 ms`）**；`FILE_FLAG_NO_BUFFERING` 模拟 NVMe 冷读时 **P50 = `699–743 ms`（P95 = `896 ms`）**。
   - 在后台 Tier 3 模拟加载推进（`4–9 s`）期间，玩家已能直接观看 4K 城市全貌并进行受限范围内的镜头平移与旋转，不再面对枯燥的静态加载插画。
3. **首帧 `Present` 零黑屏原子交接**：
   - 监听 `ui78` 完成 `4 -> 0` 跃迁且原生渲染管线完成**第一帧真实场景 `Present()`** 的精确时刻，在同一垂直同步窗口内隐藏并销毁快照覆盖层、一次性释放全部快照显存与内存，实测交接缝隙仅 **`10–21 ms`，全程 `0` 黑屏帧、`0` 闪烁**。

### 4.2 Tier 1：协同安全点城市常驻（`36.3 ms` 瞬时返城）

当玩家仅退回区域视图查看邻城或退回主菜单调整选项、随后立即返回同一座城市时，完全无需销毁并重跑几十万个模拟对象的反序列化：
- **严禁使用 Win32 `SuspendThread`**：暴力挂起线程极易把工作线程停在 CRT 堆锁、内核文件锁或 D3D9 驱动锁内部，导致主菜单 UI 线程瞬间死锁。
- **协同安全点冻结协议**：仅在主循环帧边界、且目标线程的 `CriticalSection` 持有计数严格为 **`0`** 的显式安全点进入 `WaitForSingleObject` 条件等待；挂起期间停止向 GPU 提交任何绘制（实测 21.4 万人口大城常驻后台时 **CPU 占用仅 `0.15%` 单核，GPU 提交为 `0`**）。
- **5 路单调时钟偏移补偿**：唤醒瞬间计算挂起持续时长 $\Delta t_{\text{suspend}}$，统一从引擎依赖的 `QueryPerformanceCounter`、`GetTickCount`、`timeGetTime`、UI 帧间隔计时器与音频流时钟中扣除 $\Delta t_{\text{suspend}}$，防止恢复首帧出现模拟步长爆炸或灾害/动画瞬移。实测唤醒至 4K 交互帧上屏 **P50 = `36.3 ms`（P95 = `50.7 ms`）**。

### 4.3 区域切城 `SLDelta<box>_1.mfs` 双遍加载发现与 `openscp-sdk` 联动

在测试区域内切城（例如从 `Jaguar Ridge` `box 14` 切往 `Tapir Valley` `box 13`）时，1 kHz 状态机探针捕获到了一个此前未被文档化的零售版机制：

- 当目标城市离线期间收到过邻城的模拟币馈赠、市政交易或伟大工程同步时，区域 `MetaData` 中会出现 **`simoleons != simoleonsForFrontEnd`**（例如实测 `box 13` 账面 `simoleons = 2,599`，而前端展示余额 `simoleonsForFrontEnd = 1,302,599`，差额为 130 万模拟币馈赠），同时存档目录下存在体积显著增大的增量日志 **`SLDelta13_1.mfs`（`566,260 B`，而已同步城市仅 `292 B`）**。
- 此时进入该城，引擎会自动执行**双遍加载**：
  1. **Pass 1**：`0 -> 7 -> 6 -> 4`（载入旧基础存档 `.egb` 并完成首轮 3D 资产流式等待）；
  2. **重入跳变 `4 -> 7`**：在 `ui78 == 4` 停留仅 2 个 UI tick（`~107 ms`）后，离线同步器应用 `SLDelta13_1.mfs`、将 `sim_speed` 重置为 `-1`，并**把 `ui78` 从 `4` 重新写回 `7`**（无需任何二次鼠标点击）；
  3. **Pass 2**：`7 -> 6 -> 2 -> 0`（注意第二遍排空阶段状态值为 **`ui78 == 2`** 而非 `6`！）。
- **工程准则**：
  1. **绝不可强行跳过 `4 -> 7` 第二遍模拟同步**，否则玩家会直接丢失 130 万模拟币的区域馈赠与资源交易状态；
  2. **所有加载期优化钩子（§3.4 的 `250 ms` 资产泵、§3.6 的 UI 节流与 TTL 冻结）判定条件必须同时包含 `ui78 == 6 || ui78 == 2`**，从而自动把双遍加载的两段 3D 排空耗时一并砍掉 `65%+`；
  3. `openscp-sdk` 的 `sc-save` 模块（参见 `docs/native-sdk-save-inspection-20261203.md`，已解析 `MetaData` 中的 `simoleons` 与独立前端余额）可直接通过 **`simoleons != simoleonsForFrontEnd || size(SLDelta<box>_1.mfs) > 4096`** 在启动器 UI 上提前标注“待同步区域增量（首次载入将执行双阶段同步）”。

---

## 5. 将 20 万+ 人口超大城“纯确定性首次加载”进一步压入 < 5.0 s 的收口路径

合入第 3 节八项确定性优化后，中大型城市（`Clearwater`，`box 58`）纯确定性加载已达 **`4.422 s`（`< 5 s`）**，21.4 万人口高密大城（`Anaconda Bay`，`box 11`）从 `44.11 s` 降至 **`9.92 s`**。对剩余 `9.92 s` 的逐毫秒剖析显示其时间分布高度集中：

- `ui78 == 0`（前置流读取与规则集绑定）：`~2.1 s`
- `ui78 == 7`（单线程地块/路网拓扑与属性树重建）：`~5.4 s`
- `ui78 == 6`（剩余 `23–35` 帧 D3D9 / RW4 主线程上传）：`~1.7 s`
- `ui78 == 4`（HUD 揭幕）：`~0.7 s`

在不依赖视觉快照的前提下，只需再推进以下两步，即可将 20 万+ 人口大城的**纯确定性模拟加载**同样压入 **`< 5.0 s`**：

1. **主菜单点击/悬停期异步 DBPF & RW4 预热（砍掉 `~1.7–2.2 s`）**：
   - 当玩家在主菜单选中存档或点击“继续”（甚至启动器启动游戏前，配合 `docs/native-sdk-launch-lastplayed-20261203.md` 已知的目标 `box_id`），后台线程立即预解析该存档引用的 PROP (`0x00b1b104`) -> RW4 (`0x2f4e681b`) / RASTER (`0x2f4e681c`) 闭包并在后台完成 `RefPack` 解压放入有界内存池，使 `ui78 == 6` 阶段主线程直接命中内存成品，将 `ui78 == 6` 从 `1.7 s` 压至 `< 0.3 s`。
2. **地块/路网拓扑初始化四热点原生化与只读阶段并行（砍掉 `~2.5–3.2 s`）**：
   - `ui78 == 7` 剩余 `5.4 s` 中约 `~4.0 s` 集中在四棵确定性初始化调用树：`0x008628c0`（包含耗时 `2.23 s` / 独占 `415 ms`）、`0x006dd100`（包含 `1.88 s`）、`0x0085dfe0`（包含 `1.81 s`）、`0x006f5260`（包含 `1.66 s`）及 `0x0086ea30`（独占 `141 ms`）。
   - 对其中无跨地块写依赖的包围盒/属性查询循环做原生 C++/Rust SIMD 替换或按 `box` 分片并行预计算后按原序单线程归并，可在严格保持 6 大语义根 `0` 字节差异的前提下再省 `2.5–3.2 s`，使总墙钟落入 **`4.5–4.9 s`**。

---

## 6. OpenSCP（`d3d9.dll` x86 运行时 + `openscp-sdk`）分阶段落地路线图

得益于 OpenSCP 已具备成熟的进程内 x86 `d3d9.dll` 代理层（可直接用 MinHook / inline detour 拦截 `SimCity.exe` 固定地址，无需跨架构上下文封送开销）以及 Rust 侧 `openscp-sdk`（`sc-save`、启动器与便携档案布局），建议按以下三个独立可验收的 PR 阶段演进：

### Phase 1：零状态风险的流预读与资产泵解锁（预计收益：进城提速 `60%–70%`）
- **载体**：OpenSCP 原生 x86 运行时（`d3d9.dll` 或伴随 ASI/DLL 插件）。
- **清单**：
  1. Detour `0x0046f1c0`（工作线程掩码 `0x7 -> 0xFFF`）；
  2. Detour `0x00416cd0`（识别 `App` 虚表 `0x00cf9730`/`0x00cf97b4`，在 `[*(0x00fe13bc) + 0x78] ∈ {6, 2}` 时将栈参预算提至 `250 ms`）+ `0x0045bf60` 流式突发收割 + `0x00681ac0` 首帧 `[cCityView + 0x83c] = 1`；
  3. Detour `EA::IO` 六函数（`0x008e9630`, `0x008e95a0`, `0x008e9510`, `0x008f1640`, `0x008f15a0`, `0x008f18e0`），接入 `512 × 256 KiB`（`128 MiB`）有界一致性预读池与 `cBufferedStream` (`0x00d357f4`) / `MemoryStream` (`0x00d2cf44`/`0x00d3c840`) 内联快路径；
  4. Detour `0x00a3ee00` / `0x00a369b0` 在 `ui78 ∈ {6, 2}` 期间节流隐藏 HUD Cairo 重绘，并扩容 `cTextureManager + 0xdc`（6 函数组）至 16 槽。
- **验收门禁**：进退城 10 轮无崩溃、`ui78 == 6` 帧数从 `>400` 帧降至 `<50` 帧、内核 `ReadFile` 次数下降 `>99%`。

### Phase 2：CPU 平台期削平与安全道路几何缓存（预计收益：中大城 `< 5 s`，20 万人口大城 `< 10 s`）
- **载体**：OpenSCP x86 运行时 + 独立私有缓存目录。
- **清单**：
  1. Detour `ZlibDecompressStream` (`0x00d05c00`) 与 `ZlibCompressStream` (`0x00d05c50`) 接入 64 KiB 批处理缓冲；
  2. Detour 2D 多边形裁剪三核（`0x0051e550`, `0x0051f1d0`, `0x0051f380`，保持 `FTZ` 与无 FMA 单精度序）及 `AVX2` `RefPack` 解压核（`0x0094bef0` / `0x0094c610`）；
  3. 短路 `0x004f90b0` 对 `flags & 0x2000` 3D AO 体纹理向损坏的 `GraphicsCache.package` 写入，并在缓存扫描中拉黑 `GraphicsCache.package`；
  4. Detour `0x008076d0` 与 `0x00809bb0` 落地 `SC13GC01` 静态道路/路口几何缓存（**强制包含 `0x007815c0` `cPropManager::FindOrRegisterProp` 道具注册重放**，并在 `ui78 == 0` 立即释放临时缓冲以严守 32 位 4 GB VA 预算）。

### Phase 3：`openscp-sdk` 启动器深度协同与亚秒级首帧覆盖层（预计收益：`< 0.75 s` 4K 首帧）
- **载体**：`crates/sc-save` + `crates/openscp-sdk` 启动器 + `d3d9.dll` 覆盖层呈现器。
- **清单**：
  1. 在 `sc-save` 中暴露规范化存档目录 SHA-256 指纹计算器（兼容标准 `Documents\SimCity\Games` 与 SCMOD 便携目录）以及 `SLDelta<box>_1.mfs` 双遍同步状态检测 API；
  2. 在启动器拉起 `SimCity.exe` 前，利用后台线程顺序预读目标存档 `.egb`/`.mfs` 与高频 `.package` 至操作系统页缓存；
  3. 在 `d3d9.dll` `Present` 出口保存退出末帧的轻量级 BC3/DDS 视觉快照，下次点击进城时在 `< 0.75 s` 内呈现可平移浏览的覆盖层，并于 `ui78: 4 -> 0` 首帧真实 `Present` 时零黑屏无缝交接；同进程切回主菜单时启用协同安全点挂起（`< 50 ms` 瞬时返城）。

---

## 附录：关键零售版 `SimCity.exe` 符号、虚表与偏移速查表

| 地址 / 虚表 | 符号 / 用途 | 调用约定 / 步长 / 关键字段 |
|---|---|---|
| `0x00773500` | `SC::cGameUI::Init` | `0x00773745` (`ui78: 0->3`), `0x00773751` (`ui78: 3->7`, `[this+0x10]!=0`) |
| `0x0076f0c0` | `SC::cGameUI::vt[+0x168]` (vt `0x00d278b4`) | `__thiscall`；`0x0076f0ce` 清除 `ui78` Bit 0 (`7->6`) |
| `0x007746b0` | `SC::cGameUI::HandleMessage` (vt `0x00d278a8[+0x4]`) | 收到 `0x0ebc778d` 时于 `0x00774e06` 清除 `ui78` Bit 1 (`6->4` / `2->0`) |
| `0x0076f070` | `SC::cGameUI::vt[+0x1d4]` -> `0x0076ec20` | `0x0076f07a` 清除 `ui78` Bit 2 (`4->0`)；发送 `0x0ec34770` 并调 `0x0076c090` |
| `0x0067f8f0` | `SC::cGraphicsGame::IsInitialGraphicsReady` | `__thiscall`；聚合 `0x0086e530` (`[0x00ff2d30]==0`)、`0x007fa8a0` (`+0x1b4`, 步长 `0x258`) 与 `G3b` (`+0x10c..0x110`, 步长 `0x128`, `[[[ep+0x88]+0x2c]+4] & 0x1000`) |
| `0x0046f1c0` | `cJobManager::InitWorkers` | `[esp+4]` 默认 `0x7`（3 线程）→ 扩容为 `0xFFF`（12 线程） |
| `0x00416cd0` | `App::PumpMainThreadJobs` (vt `0x00cf9730`/`0x00cf97b4` `+0xd0`) | `__thiscall(uint32_t ms)`, `ret 4`；内部 `0x00416cfb` 传 `bReturnWhenEmpty=1` (`0x004704b0`) |
| `0x0045bf60` | `cHDGraphicsManager::Update` | `__thiscall(float dt, float budget_sec)`, `ret 8`；`[this+0x1c]+0xdc` 为 RW4 流式环 |
| `0x00681ac0` | `cCityView::UpdateLots` | `__thiscall`, `ret 8`；`*(uint8_t*)(this+0x83c)=1` 触发全城地块提前入队解压 |
| `0x008e9630` / `5a0` / `510` | `EA::IO::FileStream::Read` / `SetPosition` / `GetPosition` | 虚表 `0x00d2f418`, `0x00d2f840`, `0x00d315a8`, `0x00d3c7f0`；`[this+4]=HANDLE`, `[this+0x224]=err` |
| `0x00920a10` | `EA::IO::MemoryStream::Read` | 虚表 `0x00d2cf44`, `0x00d3c840`；`[[this+4]+8]=base`, `[this+0x14]=size`, `[this+0x1c]=pos` |
| `0x0092b8b0` | `cBufferedStream::Read` (vt `0x00d357f4`) | `[this+0x54]=mState`（`3` 透传内嵌 `this+0x0c`；`0` 读 `[this+4]` 512 B 窗） |
| `0x008f1640` / `5a0` / `8e0` | `EA::IO::ReadLine` / `ReadUint32` / `WriteUint32` | `__cdecl`；进城期分别消除百万级 1B `ReadFile`、千万级双虚调与大端逐元素 `Write` |
| `0x00503a10` / `0x005036a0` | `ZlibDecompressStream::Read` (`0x00d05c00`) / `ZlibCompressStream::Write` (`0x00d05c50`) | 64 KiB 批处理消除数百万次 4B `inflate`/`deflate`（压缩策略 `Z_FILTERED`） |
| `0x0051e550` / `f1d0` / `f380` | 2D 线段/多边形裁剪三热点核 | 单次大城进城调用 `2,688` 万次；原生编译须保 `FTZ` 且禁用 FMA 收缩 |
| `0x004fb0f0` / `f80` / `a260` | `cAsyncTextureRing` (`*(0x00e4ff64) + 0xdc`) | 默认 4 槽 × 16 B；用 `0x008e7660`/`0x008e6400` (`[0x00ff9f94]`) 扩容至 16 槽（须连带 `0x004fa7a0`/`730`/`910`） |
| `0x008076d0` / `0x00809bb0` | `cGraphicsPath` / `cPathIntersection::GenerateGeometry` | 虚表 `+0x0c`；恢复 `0x008076d0` 缓存时**必须**在 `net+0x90` 上重放 `0x007815c0` (`FindOrRegisterProp`) |
| `0x00500780` / `0x00500140` | `cRasterV2::WriteResource` / `ReadResource` (`GraphicsCache.package`) | **已知原版严重缺陷**：漏乘 `volume_depth` (`[Raster+6]=16`) 截断至 `z=0` 并在 `0x0048634c` 越界读 16 KB，严禁复用 |
| `0x0094bef0` / `0x0094c610` | `RefPack::Decompress` | 头部 `0x10FB` / `0x50FB`；可用 32 B `AVX2` 匹配复制无损替换 |
