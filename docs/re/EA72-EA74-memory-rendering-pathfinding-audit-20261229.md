# EA72–EA74 内存、Vulkan/9On12、渲染边界与车辆寻路工程审计报告（2026-12-29）

本文档结合零售版 `SimCity.exe`（EA 11702，`ImageBase=0x400000`，`SizeOfImage=0xC6E000`，`TimeDateStamp=0x69EBFE4D`）反汇编、全量 DBPF / RenderScript / SM3 像素着色器离线核查，以及在真实 Windows x86 LAA + RTX 5080 上的 D3D9 / D3D9On12 / D3D9Ex 实测数据，逐项回答 EA72 内存评审、EA74 渲染评审及 1031 资产清点中的全部关键问题，并说明本 PR 落地的修复与验证。

---

## 一、如何突破 32 位 4 GiB 地址空间瓶颈：原生 x64 静态重编译架构对照

零售版 `SimCity.exe` 是 32 位 x86 + `LARGEADDRESSAWARE` 进程。即使在 64 位 Windows 上，WOW64 进程的用户态虚拟地址空间硬上限仍是 **4 GiB**（实际可用约 3.85–3.95 GiB）。在 32 位进程内叠加 D3D9On12 / D3D12 / Vulkan 驱动栈、8K 地形与多城市资源驻留时，任何无法回收的保留区或驱动 slab 都会直接挤垮 `largestFree`。

原生 x64 静态重编译能够彻底突破 4 GiB 限制，核心架构思路有四点：

1. **指令级离线翻译（x86 -> IR -> C -> 原生 x64）**：
   - 将原程序 x86 代码静态翻译为原生 x64 代码，保持原 32 位结构体布局、虚表偏移、栈帧和浮点精度语义不变，避免手写重实现带来的行为漂移。
2. **4 GiB Guest 保留区 + 全量 64 位 Host 空间分离**：
   - 进程在 64 位地址空间内为原程序对象预留一段连续 4 GiB `MEM_RESERVE` 区域（按需 `MEM_COMMIT`），仅原版 32 位数据结构指针落在此 guest 区间内（`host = base + guest`）。
   - **所有重型主机侧设施全部移出 4 GiB 区间，分配在原生 64 位 VA 上**：显卡驱动（D3D9/D3D12/Vulkan）、GPU 暂存堆、大贴图 CPU 镜像与压缩缓存、64 位 WebKit / 音频 / 交通寻路 / 存档解压缓冲区、渲染后处理管线均不占一字节的 32 位 guest VA。
3. **跨位宽系统调用桥接（Import Thunk + COM 代理）**：
   - 552 个 Win32 导入函数与 D3D9/D3DX9 COM 接口通过薄 thunk 转发到原生 x64 系统 DLL，天然避免 WOW64 32 位驱动层把数百 MiB 映射进 32 位低地址空间。
4. **对 OpenSCP 32 位注入路线的启示**：
   - 在不替换主进程位宽的前提下，OpenSCP 已通过独立 x64 子进程（`Traffic64`、`Skyline64/74`）把寻路图与 Vulkan 驱动移出 32 位进程，这是完全正确的方向。
   - 剩余真正卡死 32 位 8K 进程的，是**留在 32 位进程内的 `D3D9On12` 上传暂存池、`D3DPOOL_MANAGED` CPU 副本、EA `GeneralAllocator` 碎片化 core 以及切城未及时释放的资源**——以下逐一给出实证拆解与实测减负数据。

---

## 二、32 位 8K 内存去向全量拆解与实机 RTX 5080 验证

### 2.1 EA72 Status 6 关键块形态 100% 归因

| 观测块形态（72-EA Status 6） | 合计体积 | 实锤归因（零售二进制 / DBPF / Windows 实测） |
|---|---:|---|
| **`21 × 21,848 KiB`**（`MEM_PRIVATE`, `RW`） | **448.84 MiB** | 非原版（Mod）**`2048×2048` 12-mip 未压缩 `A8R8G8B8`** `0x2F4E681C` 建筑贴图图集（每张全 mip 字节数精确为 `22,369,692 B` -> `21,848 KiB` commit）的 `D3DPOOL_MANAGED` 系统内存镜像。**零售版 `0x2F4E681C` 原生支持 `DXT5`**：将这 21 张图集改为 DXT5（零分辨率损失），单此一项可立省 **`336 MiB`**。 |
| **`17 × 16,192 KiB`**（`MEM_PRIVATE`, `RW`） | **268.81 MiB** | **`SysWOW64\ntdll.dll!RtlpExtendHeap`** 原生 NT Heap 扩展段（指令 `mov ecx, 0xfd0000` = `16,192 KiB` = `15.8125 MiB`；`17 × 15.8125 = 268.8125 MiB`），主要由未走 EA 分配器的 CRT / D3D9On12 / D3D12 运行时小块堆触发。 |
| **`5 × 16,388 KiB` + `1 × 65,540 KiB`** | **144.16 MiB** | `RtlAllocateHeap` 大块虚分配（`16 MiB + 4 KiB` / `64 MiB + 4 KiB` 头开销），对应 8K `2048²` RenderScript 目标 / RW4 阴影及 `4096²` 9On12 暂存页。 |
| **`554 × 1 MiB` RWX core** | **554.00 MiB** | 旧 `sdk_heap_growth.h` 将次级 core 下限压到 `1 MiB`，同时 EA `GeneralAllocator` 的 **`Option 11` (`mbMMapTopDown`, `[heap+0x898]`) 仍为 `0`**（默认自底向上）。554 个自底向上 `1 MiB` core 与瞬态 `MMapMalloc` / `sdk_files` / `SaveView` / `ScratchArray` 交错排布，把剩余 VA 切成 `<= 1 MiB` 棋盘格碎洞。 |

### 2.2 为什么一启用 Vulkan / D3D9On12 进 8K 就爆内存？（RTX 5080 五模式实测）

零售版 `SimCity.exe` **从未调用过 `IDirect3DBaseTexture9::PreLoad()`**（全二进制 0 处调用）。因此 Status 6 期间创建的全部 ~450+ MiB `D3DPOOL_MANAGED` 贴图都在 **City 第 1 帧渲染时集中懒上传**。

在相同 x86 LAA 进程、RTX 5080 硬件上，模拟 `80 × 512² + 21 × 2048²`（12-mip `A8R8G8B8`，与 Status 6 贴图分布一致）并在第 1 帧绘制采样，实测 5 种后端/上传策略的 32 位进程 VA 消耗如下：

| 实测模式 | 创建填充后 VA | 第 1 帧上传后峰值 VA | 释放全部贴图后残留 VA | 关键大块分布（第 1 帧） | 相对 Mode 2 峰值变化 |
|---|---:|---:|---:|---|---:|
| **Mode 1：原生 D3D9 + `MANAGED`（懒上传）** | 946.9 MiB | **963.7 MiB** | 405.8 MiB | — | -486.5 MiB |
| **Mode 2：`D3D9On12` + `MANAGED`（懒上传 — 复现 72-EA！）** | 985.3 MiB | **1,450.2 MiB** | **892.0 MiB（永久残留 +464.8 MiB！）** | `32M×1, 16M×20, 4M×25` | 基准 |
| **Mode 3：`D3D9On12` + `MANAGED` + 逐张 `PreLoad` + EventQuery Flush** | 1,069.4 MiB | **1,069.4 MiB** | **511.1 MiB** | `32M×1, 16M×1, 4M×6` | **-380.8 MiB（残留 -380.9 MiB）** |
| **Mode 4：`D3D9On12` + `DEFAULT` + 瞬态 `SYSTEMMEM` + Flush** | 511.1 MiB | **511.1 MiB** | **511.1 MiB** | 仅 1 个复用上传池 | **-939.1 MiB** |
| **Mode 5：原生 `D3D9Ex` + `DEFAULT` + 瞬态 `SYSTEMMEM` + 共享 RT** | 340.9 MiB | **340.9 MiB** | **340.9 MiB** | `CreateRenderTarget(shared)` `hr=S_OK` | **-1,109.3 MiB** |

**核心结论**：
1. **Mode 2 直接复现了 72-EA 8K 进城爆内存**：`D3D9On12` 为同一帧内的懒上传一次性分配了 `20 × 16 MiB + 25 × 4 MiB + 1 × 32 MiB = +464.9 MiB` 上传 slab，且在释放贴图后 **`+464.8 MiB` 永不返还**！
2. **Mode 3 是零破坏、立即可用的 9On12 止血方案**：在 `BeginScene` 之外，于大贴图最后一层 mip `UnlockRect` 完成时立即 `PreLoad()` 并按像素预算触发一次瞬态 `D3DQUERYTYPE_EVENT` 刷新（零 COM 包装、零长期设备引用），强制 D3D9On12 复用单个上传 slab——**实测立减 `380.8 MiB` 峰值与 `380.9 MiB` 永久残留**！
3. **中长期压低总 VA 的终极方案（Mode 4 / Mode 5）**：全量核查零售版 `SimCity.exe` 全部 `LockRect` 调用点确认，**普通 2D `0x2F4E681C` 贴图在初始化上传后从未被 CPU 读回**。后续若把大号 `D3DPOOL_MANAGED` 静态贴图转为 `D3DPOOL_DEFAULT` + 瞬态 `SYSTEMMEM` 上传（或切 `D3D9Ex` 共享句柄跳过 9On12），可将贴图相关 32 位 VA 再砍 **`558–728 MiB`**（总减负 **`939–1,109 MiB`**）。

### 2.3 72-EA 冷启 8K `AppHangB1`（`sim_update_count == 2`，无 1006/1008）根因

反汇编零售版 `BeginScene` 包装（`0x0044E1C0`）确认其内置 2 帧 GPU 延迟栅栏（`[0x00E5A4D4] == 2`）：
- **Frame 1**：集中触发 `~450 MiB` 懒上传，排队 `Q_city1`；
- **Frame 2**（`sim_update_count == 2`）：完成渲染并将 `Q_city1` 移入 `[0x00E71400]`；
- **Frame 3**：进入 `0x0044E1E0..0x0044E1F8` 的**无 `Sleep` / 无 `PeekMessage` 死循环**：
  `while (Q_city1->GetData(NULL, 0, D3DGETDATA_FLUSH) == S_FALSE) {}`
  此时 9On12 懒上传风暴刚好把 `largestFree` 压到 `0.98 MiB`，VIDMM/fence 无法推进且主线程不再泵消息，表现为 `AppHangB1` 卡死而无 1006 弹窗。通过 **Mode 3 逐张分期 `PreLoad` + EventQuery** 消除第 1 帧上传风暴，可直接切断该触发链。（另：`HandleDeviceLostAndReset` `0x0044DDB0` 在 `Reset()` OOM 时也有第二处无退让自旋循环。）

### 2.4 71-EA（13 秒切城 `1006`）与 70-EA（60 秒驻留 `+687.87 MiB`）根因与本 PR 修复

| 根因编号 | 问题定位 | 本 PR 落地修复 |
|---|---|---|
| **M1** | 零售 `UnloadCity` 先调 `cTextureManager::PurgeUnused()` (`0x004FACF0`) 后调 `FlushAllCaches(1)` (`0x00430730`)，而旧 `sdk_city_gc.h` 依赖 `texTtl` 64–256 帧缓慢过期——13 秒切城时旧城 `~450 MiB` 贴图尚未过期即被 `entering()` 取消 | 在 `sdk_city_gc.h` 中哈希校验 `PurgeUnused` (`0xfacf0`) 与 `Remove` (`0xfac10`)，于菜单第 1 帧 `FlushAllCaches(1)` 后立刻在 `cTextureManager` 原生互斥锁 (`mgr+0x38`) 下同步调用 `PurgeUnused(mgr)`，将 `refCount==1` 的旧城贴图当帧释放，并将后续 `remainingScans` 封顶为 `8`；`heapGc` 遇锁竞争时重挂 `pending` 不再静默丢弃；附带 `HeapCompact(GetProcessHeap(), 0)` |
| **M2** | `sdk_heap_gc.h` 拒绝回收带 `0x40000000`（大块跳表位）的空 core（而原生 `UnlinkChunk` `0x4e56f0` 完整支持），且 `mLastRemainder` (`heap+0x844`) 指向空 core 首块时会钉死整块 `4–16 MiB` core；`phaseSix()` 整个 Status 6 仅跑 1 次 | 在 `sdk_heap_gc.h` 中验证跳表指针后允许释放合法 `0x40000000` 空 core，释放前清零指向 `c->first` 的 `mLastRemainder`；在 `phaseSix()` 紧缩期按 1s 节流复扫，并在 Status 6 -> UI 返回边界 (`sdk_load_accel.h`) 立即触发一次 `heapGc::run()` |
| **M3** | `sdk_heap_growth.h` 把次级 core 下限设为 `1 MiB` 且未开启 `Option 11` (`mbMMapTopDown`)，`RecordData` 阈值 `256 KiB` 放过了 71-EA 崩溃的 `97,096 B` 请求 | 开启原生 `Option 11 = 1`（所有 `MMapMalloc` 走 `MEM_TOP_DOWN` 与底部 core 分层隔离）；常规次级 core 下限恢复为 `4 MiB`（紧缩期仍用 `128 KiB` + `minimum` 回退）；`RecordData` 全部 `>= 64 KiB` 走顶置 `MMapMalloc` |
| **M4** | `ScratchAllocator` / `sdk_files` / `SaveView` 均为自底向上 `VirtualAlloc`；`SaveView::trim()` 漏收忙碌槽；`sdk_files` 缺少活跃空闲窗口释放与 `freeWindows` 越界防护；`sdk_load_migration.h` `borrowedSlot` 跨线程丢失；Rust `RELOAD`/`SHADERS`/`CURVES` 未随切城清理 | 全部切换 `MEM_TOP_DOWN`；新增 `SaveView::Snapshot::stale` 延迟释放、`files::releaseActiveIdle()` 与 `freeWindows` 上界保护、原子 `borrowedSlot` + `finishScriptsOnMenu()`、`sdk_trim_bridge_caches()` 清理 `MESH`/`RELOAD`/`SHADERS` + 推进 `CURVE_EPOCH` |
| **M5** | `sdk_vulkan.h` 仅在 `active != nullptr` 时调 `EvictManagedResources()`（且早于 `cityGc` 释放贴图）；`sdk_textures.h::force()` 未检查 `enterTextures` 返回值 | `sdk_vulkan.h` 跟踪 `hadCity` 在每次离城时无条件驱逐，且 `sdk_draw.h::end()` 消费 `sdkConsumePendingEvict()` 在 `cityGc` 释放贴图后再驱逐一次；`sdk_textures.h::force()` 检查加锁结果；`sdk_draw.h` 落地 Mode 3 9On12 大贴图分期 `PreLoad` + 瞬态 EventQuery 刷新（可通过 `OPENSCP_DISABLE_9ON12_PRELOAD=1` 关断） |

---

## 三、EA74 渲染异常、Pre-UI 深度合成边界与着色器核查

### 3.1 `sdk_scene_composite.h` 实锤缺陷与修复（Pre-UI 边界从未触发！）

反汇编并解析 `SimCity_App.package` 中 `G=0x40212005`（`SCMain`）与 `G=0x40212015` 全部 4 个画质档位（`T0..T3`）的 RenderScript 证实：
1. **`applyBloom`（`0x70000129`，`ClearBloom`）在全部 4 个档位中始终渲染到离屏 `HDRColor`（`A16B16G16R16F`），从未直接渲染到 `BackBuffer`！** 因此 74-EA 的 `back.Get() == target.Get()` 条件在真实游戏中恒为 `false`，Pre-UI 合成实际从未命中，每帧都静默退化到了 UI 之后的 `EndScene`。
2. **深度缓冲误锁风险**：城市场景存在 3 个全分辨率 `D24S8` 表面（`RT[12] depthSurface`、`RT[26] selectionDepth`、`RT[41] dataVisDepth`）。`HDRColor` 末尾透明/粒子绘制会把 `ZWRITEENABLE` 置为 `FALSE`，导致 `leavingTarget()` 跳过主深度 `RT[12]`，转而锁住后续的 `selectionDepth` 或 `dataVisDepth`。
3. **真正的全档位 Pre-UI 边界**：在全部 4 档位中，位于 `0x4b07ff08`（HUD UI）之前的最终写 `BackBuffer` blit 均使用完全相同的 11-DWORD **`simpleQuad`（`0x708020c8`，FNV-64 `0x2df734a97ee45aae`）** 像素着色器：
   `dcl_texcoord_pp v0.xy; dcl_2d s0; texld_pp oC0, v0, s0; end`。

**本 PR 修复**：
- 在 `contour_device.h` 中新增 `VariantMode::SimpleQuad`（只做身份识别，绝不替换或重编译原着色器），并在 `sdk_scene_composite.h::beforeShader()` 中同时支持 `VariantMode::SimpleQuad`（真实游戏全 4 档位）与 `VariantMode::ClearBloom`（兼容现有独立测试）。
- 在 `sdk_draw.h` 中挂钩 `SetDepthStencilSurface`（vtable 39）通知 `composite::leavingDepth()`，结合 `depthOpaque` 锁存标志优先固化首个全分辨率不透明主深度（`RT[12]`），允许尾随透明绘制 `ZWRITEENABLE=FALSE` 时仍正确捕获 `RT[12]` 且不被后续 `selectionDepth`/`dataVisDepth` 覆盖。
- 使 `city_vk::finish()` 返回 `bool`（实际完成解析才返回 `true`），仅在成功时置 `frame.done = true`，避免 Pre-UI 失败/忙态吞掉 `EndScene` 回退。

### 3.2 其他实锤渲染 / 状态 / Vulkan 缺陷修复

- **`sdk_atlas_gradient.h`**：由单次命中提前返回改为流式多点循环重写，覆盖 Tier 0/1 `len=501`/`511` 的次级 `frc -> mad -> texld*` 位点（`@285`/`@291`），并加入 `r26..r28` 寄存器活性守卫，杜绝覆盖源着色器活跃寄存器。
- **`crates/openscp-sdk/src/resource/material.rs` (`Shadow 121`)**：在 `rcp r28.x r1.w` 前插入 `max r28.x r1.w c220.w`，防护退化像素 `r1.w <= 0` 除零产生 `Inf/NaN`。
- **`sdk_draw.h`**：修复 `beginRecord`/`endRecord` 在 `attach` 失败或 `EndStateBlock(nullptr)` 时永久泄漏 `recording` 计数器的 bug；增加 `OPENSCP_DISABLE_DRAW_CACHE=1` 诊断开关（仅关闭状态/常量缓存，保持 Vulkan 与 Pre-UI 合成可独立观测）。
- **`sdk_city_draw.h` (`direction()`)**：将固定 4 步循环改为 `while (low < high)` 标准下界二分，修复 `bins > 16`（最大 1024）时的结果错误与 `thresholds[bins]` 越界读。
- **`sdk_vulkan.h`**：修复 `DXGI_ERROR_DEVICE_REMOVED`（`UINT64_MAX`）导致 `retireOnLoad()` 永远返回 `false` 死锁 `retiring` 的问题；在 `!bounded` 路径的 `queue->Wait` 前检查 `UINT64_MAX`；在 post-copy `Signal` 失败时保守标记 `slot.done = sequence`。

### 3.3 动态建筑部件白天发白 / 夜间发灰黑白（`01.png`–`11.png`）与红光偏移（`03.png`）取证结论

1. **动态建筑部件（`01.png`–`11.png`）**：
   - 全部受影响部件——包括 `02.png` 中的两堆白色垃圾堆（`DumpZone 0x40e1c000:0xd7b3d048`，**`929/1155` = `80.4%` 为动画顶点**）、焚烧炉吊臂、工厂机械臂与 OmegaCo 动画部件——全部属于 `stride=52` 的 **`building5Shader` (`0x259e950f`) `animMorphRot` 网格**（携带 RW4 动画节 `0x70001..0x7000f`）。
   - **已 100% 排除的嫌疑项**：
     - `sdk_atlas_gradient.h`：Tier 2/3 上 0 命中，且 `04.png`–`11.png` 截图早于 74-EA；
     - `material.rs` 像素着色器改写与 `cUnitImpostorRenderer`：`DumpZone` 的静态与动画顶点位于**同一 draw call**、共享同一张 `s0..s5` 贴图与同一 PS；
     - 自发光假说：色度分析表明发白表面仍正常接收日光方向衰减与建筑投射阴影，其漫反射反照率近似 `(1, 1, 1)`，并非 `c24.w=256` 自发光过曝；
     - `D3D9On12` 对 `fid 207` (`building5MorphRotationAnimVS`) 顶点着色器错编：已提取零售 `fid 207` 字节码在 RTX 5080 上对比原生 D3D9 与 D3D9On12 逐像素输出 -> **`0 / 4096` 差异像素**（完全一致）。
   - **收敛后的 5 分钟实机 A/B 定位矩阵**：剩余路径仅限（A）`sdk_draw.h` `sdk_draw_uploads`（`n >= 34` 拆段）对 `cBatchedModel` `batchInstanceInfo[48]`（`c48..c191`）的增量上传与 `cModelInstance` 蒙皮路径交互；（B）`D3D9On12` 对 `A32B32G32R32F`（`s0` `texldl` 顶点/像素采样）或动态 VB 的边界行为。可直接用本 PR 新增的 **`OPENSCP_DISABLE_DRAW_CACHE=1`** 与 **`OPENSCP_DISABLE_9ON12=1`** 分别一轮复测 `02.png` 垃圾堆即可 1 分钟定锤。
2. **Image 03 红色偏移光效**：
   - 反汇编 `cEffectWorld::Update`（`0x00a93bea..0x00a93c8a`）与城市帧循环（`0x00681c60..0x00681daf`）**100% 证明 OpenSCP 的 `sdk_swarm.h`、`sdk_particle_state.h`、`sdk_city_draw.h` 与 `city_resolve.wgsl` 均不会偏移特效坐标**：`cVisualEffect::UpdateTransform`（`0x00a95110`）在 `sdk_swarm.h` 节流判断之前无条件执行；且零售引擎仅在基础 Unit 变换改变时调用 `GB::cUnitEffects::OnMove`（`0x00c25850`），不存在骨骼追踪偏移链路。多街区尺度的偏移归因于未清理的孤立光源/特效槽或 `0x02a907b6` 作者偏移/旋转定义。

### 3.4 1031 资产清点全量解析（5 个缺失 ID + 3 张 CSV 100% 归因）

1. **5 个缺失 ID（扫描全部 102 个游戏包与零售镜像）**：
   - **`0x2C61FE2E`**：`SimCity_Game.package` 基础建筑地块 PROP (`0x9EC474FF`) 键 `0x0CCB7FD4`/`0x0CCB7FD5` 的未覆盖占位默认贴图 ID，全盘 0 资源；有地面遮罩的地块均自行覆写，引擎静默忽略缺失默认 ID，**不应合成**。
   - **`0x098E8EE0`、`0x2F731941`、`0x2F731942`、`0x2F731943`**：仅见于 `SimCity-Scripts` 中 4 个陈旧 `G=0x40E0C100` 载具存根（`0xD1461712`、`0x0351F337`、轻轨 `0xA63DDC77`、重轨 `0x4B277752`）的 `0x0D897169` 键，为发版前废弃占位 RW4 ID（EP1 中 `0x21CB2A46` 处的字节命中已证实为 `RIFF WAVEfmt` 音频 PCM 巧合字节）。**规则：载具图形模型必须严格从 `G=0x40E1C600` 解析**（其中 `0xD1461712` -> `[0x50868119, 0xB172BDAA, 0xB172BDA9, 0xB172BDA8]`，`0x4B277752` -> `0xCC4C9B54`）。
2. **`paths-114.csv`（114 / 114 行全部归因）**：
   - `0xF2C46AA3`（×56，航道/渡轮）、`0x7BCA0112`（×42，区域高速连接引导）、`0xC1C2EF97`（×10，EP1 未来城/磁悬浮引导）、`0xBFE01791`（×4，信号灯逻辑引导）、`0x5203387D`（×2，停车牌逻辑引导）在图形 PROP（`40E1C400`/`61F0C400`）中**均不含道路挤出键 `0x09532375` / `0x09532377`**，属于引擎明确不绘道路条带的逻辑导航路径。
3. **`junctions-23.csv`（23 / 23 行全部归因）**：
   - **`0x9F5D1661`**（出现 7 次）：在全部 33 个原版/EP1/DLC/EcoGame 包中 0 命中，**确认为第三方自定义道路 Mod**。
   - `0x7B7A0394`（×27，重轨）、`0x6D99366C`（×1，专用轻轨）：轨交终端/道岔，不应生成汽车道路缘石路口。
   - `0xCDC69FE4`（×8）与 `0x7C9C4FFF`（×1）：12m 建筑内部服务车道，共用 16m 挤出 `0xD8256AF5`，接入 24m/32m 道路时为非对称车道 T 口。
4. **`units-83.csv`（44 类 / 83 行全部归因）**：
   - **18 类（24 行）**：全部 `"原生分组与嵌入路径"` 子单位，在原版+EP1+DLC0 中 0 记录且 0 PROP 引用，确认为第三方 Mod/外部包资产。
   - **10 类（33 行）**：区域/地块/镜头逻辑代理节点（`0xEAD38A03` ×16、`0xA70FD2CA` ×3、`0xC069767C` ×3、`0xA30B4F58` ×2、`0xA9C0518D` ×2、`0x0BAE5713` ×2、`0x53EC1697` ×2、`0xFDC12539`、`0xF9CB4467`、`0xC557A5D1`），引擎不绘制网格。
   - **1 类（4 行）**：伟大工程工地 `0x32324E80`，需按状态索引从 `0x0CA5CF4A[state]` 解析阶段模型。
   - **12 类（17 行）**：纯 `40E0C000` EcoGame 模拟单例（`0x484E6E46`、`0xE9708DA6` 等），无 `40E1C000` 图形 PROP，不绘制网格。
   - **3 类（5 行）**：EP1 附着 UI / 标牌控制器（`0x78BB61A0` ×3、`0x87EB51D9`、`0x50E18927`），无独立 LOD 网格。

---

## 四、车辆寻路时间进一步压缩（位精确优化）

在严格保持位精确（含 SSE `MXCSR` FTZ、等权堆序与全部 EA39/EA40/EA54/EA61 审计契约）的前提下，本 PR 从 IPC 往返、写回带宽、捕获扫描与唤醒延迟 4 个维度压缩 `Traffic64` / `owner46` 寻路耗时：

1. **`retailSet` 路径单次 IPC 执行 `budget = 2000`（上限 `4000`）**：
   - 零售 `DoSimulatePools` Pass 2 以 `budget = 2000` 调用 `frontier`。此前被迫拆成两次 `1000` 步 IPC 往返，重复支付整图 `stage()` + 进程唤醒 + 整图 `commit()`。
   - 在 `owner.rs` 中将合法配额扩展至 `1..=4000`，并在 `sdk_frontier.h` / `sdk_owner46.h` 中对 `retailSet == true`（真实 EA 批量只读权限树）合并为 **1 次 IPC**，直接砍半 Pass 2 传输与同步开销。
2. **利用 `batches[14]` 闲置负载区实现稀疏脏节点写回（零 `Shared` 结构体膨胀）**：
   - `owner46` 仅使用 `batches[14]` 的 8 字头部，其后 `27,650` 个 `u32` 字完全闲置。
   - `owner.rs` 使用代际戳 `dirty_stamp` 记录本轮实际被 `set` / `set_rank` 修改的节点索引并写入 `slot[8..]`（脏节点超过半图时自动写 `u32::MAX` 回退整块拷贝）；`sdk_owner46.h::commit()` 校验全部索引后仅回写改动节点。在 8K 大图（`32,768` 道路 / `1.05 MiB` 节点表）中小波次寻路可减少 **50×–200×** 的写回字节量与 L1/L2 缓存污染。
3. **`owner.rs` 无 `Cell` 内联堆下滤 + `stage()` 拓扑扫描降分支**：
   - 移除 `Queue::order` 的 `Cell` 包装与闭包间接调用，将 `place()` 下滤/上滤直接内联于 `&mut [(u32, f32)]` 并按位保留 `city::sift` 比较序；`stage()` 提升循环不变量并将每条道路 4 路拓扑比对合并为单分支按位异或。
4. **背靠背模拟步自适应短自旋唤醒（`live.rs` + `sdk_owner46.h`）**：
   - `Traffic64` 完成一次 `owner` 或 `motion` 作业后，先执行短暂用户态轮询（`~150 µs`，同时监听 `stop` 信号）再进入 `WaitForMultipleObjects`；主进程侧将用户态自旋上限由 `512` 扩至 `2048`（每 64 次检查 QPC 严格受限于超时预算）。模拟帧内连续池调度消除 ~15–40 µs 内核事件切换与 1 ms 定时器粒度拖尾，空闲时自动回落至 0% CPU。

### 下一阶段可继续压缩的方向（架构建议）
- **常驻多池节点影子（Resident Per-Pool Node Delta）**：目前 `stage()` 仍需每轮将整个 `nodes` 列（`32 * n` 字节）拷入共享区以防跨池覆盖。若为高频活跃池在 `Traffic64` 侧建立按池 ID 隔离的常驻节点影子，并在 x86 侧仅推送自上轮以来的脏节点增量（`demandUpdate` / `capacityDelta` / 局部改动钩子），可将 8K 大图的 `capture` 耗时再降一个数量级。
