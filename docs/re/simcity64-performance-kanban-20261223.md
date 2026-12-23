# SimCity64 v5.6.1 性能迁移清单 · 2026-12-23

Kanban 项目 SCP，汇总 SCP-89。22 项中核心代码接入 3 项，部分接入 9 项，待迁移 7 项，待核实 1 项，架构评估 2 项。按工作包统计，工作量不同，不推算完成百分比。

以 24-EA 为已打包基线。[PR #42](https://github.com/Fluffy-SC2013/fluffy-open-scp/pull/42) 已合入 SDK，未进入 24-EA。安装回执不能证明每条路径在城市中执行。下列项目均未完成统一的 2K 与 80 万人口 8K 对照验收。

首批 M01–04 合并验证模拟与交通，第二批 M05–08 验证进城。按同一存档分别列冷启动、同进程重载、重启重载、改路后重载，区分首图与可交互。持续运行记录模拟推进、帧时间尾部和内存峰值。保留主线程回调、8K 功能与原版回退。仅使用离线回放、已有回执与用户实机反馈。

[样本指纹与反汇编依据](simcity64-portable-561-20261221.md)。从 bin 下 SimCity64.exe 与 DLL 提取 SC2013_ 后连续至少三个大写字母、数字或下划线的 ASCII 串，去重共 400 条。下方省略前缀。按名称归类仅供定位，含诊断与配置，不能证明默认启用、性能收益或所有内部算法。M13、M14 为相近目标，未证明位级对应。

## P0

### SCP-90 · M01 模拟线程与事务边界（部分）

sdk_city_thread.h、9555f3e8 已有常驻数值线程，20-EA 跨线程回调崩溃后 21-EA 恢复主线程规则和事务。

下一步须对纯规则按依赖拆批并跨帧计算，主线程有序提交。验收时检查128 帧逐 tick 比对，暂停、重载和退出无迟到写入，EAWebKit 始终在主线程。

相关字段 `RB_ASYNC_SIM`、`RB_DRAIN_SLICES`、`RB_DRAIN_SPILL_MAX`、`RB_SIM_IMP_CADENCE`、`RB_SIM_SLICE_MS`、`T10_1_SIM_DECOUPLE`、`T10_1_SIM_HZ`

### SCP-91 · M02 交通寻路全链路与帧预算（部分）

afa571c0、fe8a1422 已接堆、邻接、转向与松弛，尚非整批路径求解。

下一步须批量路由请求共享只读路网，变更时取消过期结果。验收时检查单行、逆行、断路、同权路径及修路回放逐条同成本同顺序，列出队列尾延迟。

相关字段 `RB_NATIVE_ROUTE`、`RB_ROUTE_BUDGET`、`RB_ROUTE_FRAME_MS`

### SCP-92 · M03 交通分配与原生运输更新（部分）

f69ea57d、c9e084b3 已有流量分桶、分配与代理查询，未确认车道均衡语义。

下一步须按路口批处理需求与运力，独立核对车道策略。验收时检查拥堵和路口删除回放保持总量、余数、队列顺序，车道策略单独开关。

相关字段 `RB_NATIVE_TRANSPORT`、`RB_TRANSPORT_HZ`、`T12_LANE_BALANCE`、`T12_LANE_LOG`

### SCP-93 · M04 城市汇总与并行作业调度（部分）

e23c3dc3、a1e9fb13 已有并行汇总与分段校正。

下一步须引入可调工人数、渲染预留、空闲让出和确定性归并，核实 P02 发射路径。验收时检查1/2/4 工人同输入逐帧结果一致，报告主线程等待与峰值占用。

相关字段 `GB_THREADS`、`GB_WORKERS`、`JOBS_AVOID_ECORES`、`JOBS_PIN`、`JOBS_RENDER_RESERVE`、`JOBS_SPIN_US`、`JOBS_WORKERS`、`RB_NATIVE_SUM`、`RB_SIM_WORKERS`、`T10_P02A`、`T10_P02B`、`T10_P02B_ARM_FILE`、`T10_P02B_CHECK_PAUSED`、`T10_P02B_DEFER`、`T10_P02B_INJECT_FRAME`、`T10_P02B_INJECT_RNG`、`T10_P02B_LOCKSTEP`、`T10_P02B_LOCKSTEP_KEEP_VANILLA`、`T10_P02B_LOCKSTEP_MAX_FRAMES`、`T10_P02B_LOCKSTEP_MAX_PAUSED`、`T10_P02B_MEM_LOG`、`T10_P02B_NO_FAST_EMIT`、`T10_P02B_PAR_HASH`、`T10_P02B_PAR_MAX_FRAMES`、`T10_P02B_PAR_REPS`、`T10_P02B_PROBE`、`T10_P02B_PROBE_MAX_FRAMES`、`T10_P02B_PROFILE_S1`、`T10_P02B_THREADS`、`T10_P02B_TIMING`、`T10_P02B_TIMING_MAX_FRAMES`

### SCP-94 · M05 道路路口持久几何缓存与修路失效（部分）

3a56fa6b、sdk_mesh.h 仅兼容几何跨载入复用，材质与道具归游戏持有，未证实跨进程磁盘命中。

下一步须按存档及路网内容分键持久化，重绑材质，局部修路按预算失效。验收时检查冷启、重启、换城、损坏、首次修路和撤销逐项验证顶点索引及材质，禁止持久化指针。

相关字段 `T10_L02B_LIVE_ROAD_BUDGET_US`、`T10_L02B_P1`、`T10_L02B_P1_DIR`、`T10_L02B_P1_FILE`、`T10_L02B_P1_ISECS`、`T10_L02B_P1_KEY_SALT`、`T10_L02B_P1_OUT`、`T10_L02B_P1_PATHS`、`T10_L02B_P1_READONLY`、`T10_L02B_P1_SAVE_DIR`、`T10_L02B_P1_SHADOW`

### SCP-95 · M06 进城调度与纹理完成队列（部分）

9a9e698e、050ac51a 已接有界收割及 16 槽，默认 16 不等于可安全扩至 64。

下一步须核对 UI 2/4/6 分支、250ms 预算、512 次与 160ms 上限、在途去重及分配回退。验收时检查回放空队列、慢任务、重复请求与分配失败，不提前就绪，分别记录冷载和热载。

相关字段 `T10_L02`、`T10_L02B`、`T10_L02B_MASK`、`T10_L02B_O6`、`T10_L02B_O6_OUT`、`T10_L02B_O6_PROF`、`T10_L02B_O6_SLOTS`、`T10_L02B_PROF`、`T10_L02_MASK`、`T10_L02_PROF`、`T10_L02_PROF_OUT`、`T10_L02_SHADOW`、`T10_L02_SHADOW_OUT`

### SCP-96 · M07 文件预读、小读与分块解压（已接入）

2475aeee、d375dd1a、ee8b3388 已接流窗口、连续 inflate、元数据和负载复用。

下一步须补齐压缩写出开关语义核对，减少跨窗口拷贝。验收时检查4 字节读、跨块、字节序、定位、短读和截断逐字节一致，列底层读取和解压调用数。

相关字段 `T10_L02B_O3`、`T10_L02B_O3_COMP`、`T10_L02B_O3_OUT`、`T10_L02B_O3_SHADOW`

### SCP-97 · M08 几何裁剪与退化边界（已接入）

e00d8aac、d8fa0cb7 已接裁剪与不相交块跳过。

下一步须扩大连续多边形批次，维持浮点顺序与别名规则。验收时检查三入口逐位比对重叠缓冲、退化边和边界点，记录跳过块数。

相关字段 `T10_L02B_O1`、`T10_L02B_O1_OUT`、`T10_L02B_O1_SHADOW`

## P1

### SCP-98 · M09 行人、车辆与群组更新分频（待迁移）

已有模拟时钟，不代表各类对象已分频。

下一步须独立设置行人、车、灯光和群组时钟，限制补帧并插值。验收时检查快进、暂停、旋转和跳帧下无倒退或重复更新，统计各类每帧工作量。

相关字段 `RB_LIGHT_HZ`、`RB_LIGHT_MAX_DT`、`RB_PED_HZ`、`RB_PED_MAX_DT`、`RB_VEH_INTERP`、`RB_VEH_INTERP_MAX_SKIP`、`RB_VEH_INTERP_SKIP_FULL`、`RB_VEH_MAX_DT`、`T10_1_AGENT_HZ`、`T10_2_SWARM_HZ`、`T10_2_SWARM_SPLIT`

### SCP-99 · M10 阴影级联错峰与辅助通道分频（部分）

sdk_city_draw.h 已按投影输入复用静态阴影。

下一步须按平移、旋转、缩放和日照变化分级刷新。验收时检查静止复用，镜头跳变立即刷新，日夜切换不残影，列各级更新次数。

相关字段 `T10_1_SHADOW_CADENCE`、`T10_1_SHADOW_STAGGER`、`T10_1_SHADOW_STAGGER_SPEC`、`T10_2_AUX_CADENCE`、`T10_2_FORCE_ALL_SHADOWS`、`T10_2_GUEST_SHADOW_SKIP`、`T10_2_SHADOW_CADENCE`、`T10_2_SHADOW_CAM_EPS`、`T10_2_SHADOW_PAN_DZ_M`、`T10_2_SHADOW_PAN_JUMP_M`、`T10_2_SHADOW_PAN_STAGGER`、`T10_2_SHADOW_ROT_EPS`、`T10_2_SHADOW_SUN_DEG`、`T10_2_SHADOW_ZOOM_EPS`

### SCP-100 · M11 粒子批次与动态顶点缓冲（部分）

ed6acdc8、30508482 已做分组过滤与展开。

下一步须合并兼容上传，缓存动态顶点缓冲，设备重置时清理。验收时检查烟雾、车流和透明叠加保持绘制顺序，记录锁定次数和上传字节。

相关字段 `T10_2_PARTICLE_BATCH`、`T10_2_PARTICLE_VB_FAST`、`T10_2_PVB_CACHE`

### SCP-101 · M12 建筑地形 LOD、AO 与空轮廓剔除（待迁移）

已有地形热点优化，尚无整套可见性策略证据。

下一步须按屏幕面积和视距剔除，加入切换滞回及近景保护。验收时检查2K 和 8K 缩放回放比较提交量，保留近景窗灯、内景及选中轮廓。

相关字段 `RB_AO_CULL_V2`、`RB_AO_MIN_AREA`、`RB_EMPTY_OUTLINE_SKIP`、`RB_FIX_IMPOSTOR_SWAP`、`RB_TERRAIN_DIAG`、`T10_2_AO_CULL`、`T10_2_AO_MIN_AREA`、`T10_2_BLDG_LOD_SCALE`、`T10_2_LOD0_DIST_SCALE`、`T10_2_LOD0_SCALE_BIAS`、`T10_2_TERRAIN_LOD_MULT`

### SCP-102 · M13 D3D9 状态去重与稀疏常量提交（已接入）

c062fe6a、ff8b1c0c、sdk_draw.h 已接常量、混合、深度、变换及视口复用。

下一步须复核剩余重复写入及无效化范围。验收时检查状态块、目标切换和设备重置后回放一致，保留调用数对比。

相关字段 `RB_ZC_MASK`、`T10_1_GPU_OPT`、`T10_1_GPU_OPT_MASK`、`T10_1_GPU_PASS_OUT`、`T10_1_GPU_PASS_PROF`、`T10_1_GPU_TS`

### SCP-103 · M14 后处理去重与水面 SSR 成本控制（部分）

#42 合并 774aae69，1da9aea2 验证 SSR 14+4+1 次深度读取，未实现完整后处理去重。

下一步须独立划分水面质量档、重复通道消除、纹理过滤与目标分级。验收时检查各档 75 材质回放通过，比较水面覆盖率与采样成本，保留玻璃假内景、夜间倒影和 UI。

相关字段 `RB_AF_MAX`、`RB_AF_SEC`、`RB_POST_DEDUP`、`RB_POST_V3`、`RB_SMART_AF`、`T10_1_FAST_POST`、`T10_2_POST_V2`、`T10_2_RT_TIER`、`T10_2_SKIP_DUP_POST`

### SCP-104 · M15 资源驻留、预热与着色器缓存（待迁移）

已有 DBPF 预读，未确认显存资源驻留策略。

下一步须按 x86 可用地址空间限制驻留并实现版本化预热失效。验收时检查冷暖启动、资源替换和低内存回退不串版本，列峰值与淘汰数。

相关字段 `DISABLE_WARM_CACHE`、`NO_SHADER_CACHE`、`RESIDENT`、`RESMGR_STATS_OUT`、`T10_RESMGR`

### SCP-105 · M16 场景发布、可见集和多线程绘制准备（待迁移）

样本含 cull_stats、publish_cost、live_reader 和跳过回读字段，具体阶段待核。

下一步须先做只读场景快照和并行剔除，主线程提交，核对离屏与免回读条件。验收时检查同帧可见集和透明排序一致，设备丢失不消费旧快照，统计回读次数。

相关字段 `RCQ_DUMP`、`RCQ_DUMP_FRAMES`、`RCQ_DUMP_INLINE_EXT`、`RCQ_DUMP_WAIT_CMD`、`RESPACK_DUMP`、`RESPACK_FRAMES`、`RESPACK_PASSES`、`RESPACK_WAIT_CMD`、`T10_1_NATIVE_SCENE`、`T10_NR_COMPARE_DIR`、`T10_NR_MT`、`T10_NR_MT_SPIN_US`、`T10_NR_SHADOW`、`T10_R05A`、`T10_R05A_CHECKSUM`、`T10_R05A_LA01_MODE`、`T10_R05A_LA02`、`T10_R05A_LA03`、`T10_R05A_LA03_QUEUE`、`T10_R05A_LA03_STRIDE`、`T10_R05A_LA04_MODE`、`T10_R05A_NEAR_PLANE`、`T10_R05A_READER_TEST`、`T10_R05A_SKIP`、`T10_R05A_SKIP_HARD_ZONE`、`T10_R05A_SKIP_MASK`、`T10_R05B`、`T10_R07`、`T10_R07_SKIP`、`T10_R08`、`T10_R09`、`T10_R09_CHECKSUM`、`T10_R10`、`T10_R10_CHECKSUM`、`T10_R10_NEAR_PLANE`、`T10_R11`、`T10_R11_CHECKSUM`、`T10_R12`、`T10_R14B`、`T10_R16_COLD_WARMUP`、`T10_R16_DECOUPLED`、`T10_R16_DECOUPLED_OFFSCREEN`、`T10_R16_NEG_`、`T10_R16_NO_MAIN`、`T10_R16_NO_SKIP`、`T10_R16_PUB_ALL`、`T10_R16_ROUNDTRIP_DIR`、`T10_R16_ROUNDTRIP_EVERY_FRAMES`、`T10_R16_ROUNDTRIP_EVERY_SEC`、`T10_R16_ROUNDTRIP_MAX`、`T10_R16_ROUNDTRIP_WARMUP`、`T10_R16_RT_DIR`、`T10_R16_SKIP_READBACK`、`T10_R16_SUPPRESS_D3D9`、`T10_R16_VERIFY_SKEL`、`T10_R16_WARMUP`

## P2

### SCP-106 · M17 城市快照、区域切换与常驻上限（29-EA 部分迁移）

样本有城市数和 RAM/VRAM 闸门，未验证快照是否包含可运行模拟状态。

下一步须区分展示快照与可交互城市，先在离线副本验证分块读取及内存回退。验收时检查换城、版本变化、内存不足和损坏时回原读档，分别报告首图和可操作时间，不改用户存档。

相关字段 `T10_L03`、`T10_L04`、`T10_L04_ALLOW_REGION_VSNAP`、`T10_L04_AUTO_RESIGN`、`T10_L04_AUTO_SAVE_ON_EXIT`、`T10_L04_DISABLE_MASK`、`T10_L04_MAX_PATH`、`T10_L04_MAX_RESIDENT_CITIES`、`T10_L04_MIN_SNAP_AVAIL_MB`、`T10_L04_MIN_SYS_AVAIL_MB`、`T10_L04_RESIDENT_RAM_MB`、`T10_L04_RESIDENT_VRAM_MB`、`T10_L04_UNBUFFERED`、`VSNAP_AUTO_CLICK`、`VSNAP_AUTO_SAVE`、`VSNAP_BAKE_ON_SAVE`、`VSNAP_BOX_ID`、`VSNAP_DLL`、`VSNAP_DUMP_BMP`、`VSNAP_IO_CHUNK_MB`、`VSNAP_IO_QD`、`VSNAP_PREBUILD`、`VSNAP_PRESENT`、`VSNAP_PRESENT_H`、`VSNAP_PRESENT_MODE`、`VSNAP_PRESENT_W`、`VSNAP_SHADER_DIR`、`VSNAP_SHADER_PACK`、`VSNAP_STAGING_MB`、`VSNAP_THREADS`、`VSNAP_UNBUFFERED`、`VSNAP_VALIDATION`

### SCP-107 · M18 UI 合成、输入延迟与帧节奏（29-EA 部分迁移）

样本含 UI 与延迟字段，S03/S04 归属需离线核对。

下一步须分离 UI 重绘、输入与呈现节奏，限制等待和重复合成。验收时检查菜单、拖动、暂停、失焦恢复回放无输入丢失，WebKit 不跨线程。

相关字段 `DISABLE_PDR`、`EAW64`、`EAW64_DEBUG_LOG`、`EAW64_DLL`、`EAW64_UNIMPL_OUT`、`EAW_DUMP_EXIT_AFTER`、`EAW_DUMP_FIRST_SURFACE`、`EAW_DUMP_MIN_NONBG`、`EAW_DUMP_SKIP_COUNT`、`EAW_LOG`、`EAW_SEQ_TRACE`、`EAW_SEQ_TRACE_MAX`、`EAW_SEQ_TRACE_SKIP_HOT_TEXT`、`EAW_SEQ_TRACE_SKIP_NATIVE`、`EAW_UI_WALL`、`FORCE_NO_VSYNC`、`MAX_FPS`、`PDR_FXAA`、`PDR_MAX_HZ`、`PDR_SAMPLER_AA`、`PDR_TAA`、`PDR_WARP`、`SLEEP_CAP_MS`、`T10_1_UI`、`T10_INPUT_STAMPS`、`T10_S03`、`T10_S03_LATLOG`、`T10_S03_MODE`、`T10_S03_SHADOW`、`T10_S03_SHADOW_OUT`、`T10_S03_SHADOW_TOL`、`T10_S04`、`T10_S04_TRACE`、`T10_S04_TRACE_MOVES`、`T10_U04`、`T10_U04_ALLOW_MIDFRAME_CLICK`、`T10_U04_HOST_MASK`、`T10_U04_KEEP_ORIG_DLL`、`T10_U04_OPT_MASK`、`T10_U04_PROF`、`T10_U04_PX_PROF`、`UI_CLICK_DIAG`、`VSYNC`、`WAIT_CAP_MS`

### SCP-108 · M19 下一代 DBPF 与增量数据复用（29-EA 部分迁移）

只有字段和分歧报告线索，未确认默认开启或实际用途。

下一步须离线确认读路径、脏块与内容索引关系，再实现兼容只读缓存。验收时检查原包、增量包、损坏索引和回绕读取与原结果一致，未知版本回退。

相关字段 `T12_DEEP_MERKLE`、`T12_NEXTGEN_DBPF`、`T12_OBSERVE_DEEP`、`USE_WRITE_WATCH`

### SCP-109 · M20 未归类的原生层与调度开关（待核实）

仅识别到符号、统计模板及开关名。

下一步须逐项核对调用点、线程归属、默认值和 x86 是否已有等价路径。验收时检查每个编号给出静态依据和移植或排除结论，翻译器专属成本不得计为 x86 收益。

相关字段 `T10_1_FAST_STALLS`、`T10_1_NATIVE_SIM`、`T10_1_V4_HOT`、`T10_C03_FCW_FIX`、`T10_J01`、`T10_NATIVE`、`T10_NATIVE_LAYERS`、`T10_NATIVE_STANDBY`、`T10_P05`、`T10_P05_PROBE`、`T10_P05_PROBE_OUT`、`T10_P05_STATS`、`T10_P05_STATS_OUT`

## P3

### SCP-110 · M21 Vulkan 世界与 UI 呈现、管线缓存（架构评估）

64 位独立世界和 UI 后端，现有 32 位为 D3D9。

下一步须评估独立兼容后端、管线缓存及帧同步边界。验收时检查列出 x86 依赖与回退矩阵，缺后端时 D3D9 正常，禁止直接加载 64 位 DLL。

相关字段 `DXVK_HIDDEN_PRESENT_CADENCE`、`KMT_TRY_R32F`、`T10_2_KMT_PIPELINE`、`VK_HDR_PIPE`、`VK_PRESENT`、`VK_PRESENT_MODE`、`VK_REC_DIR`、`VK_REC_MAX_FRAMES`、`VK_REC_STRIDE`

### SCP-111 · M22 超分辨率、帧生成与低延迟（架构评估）

样本有相关配置和 shim，未核实 x86 支持。

下一步须核对运动矢量、深度、UI 分离与硬件依赖，HDR 只作为组合兼容项。验收时检查明确支持或排除依据，区分真实模拟帧与生成帧，硬件不支持时回原呈现。

相关字段 `DLAA_JITTER_DISABLE`、`DLAA_JITTER_EXPERIMENTAL`、`DLAA_JITTER_INVERT`、`DLAA_NO_JITTER`、`DLSS_AA`、`DLSS_MFG`、`DLSS_PRESET`、`HDR`、`HDR_AGX_KNEE`、`HDR_DIAG_DUMP`、`HDR_DIAG_FRAME`、`HDR_FORCE`、`HDR_LINEAGE_DUMP`、`HDR_PEAK_NITS`、`HDR_UI_NITS`、`MFG_FORCE_PACING`、`REFLEX`、`REFLEX_FPS_CAP`、`SL_LOG_STDERR`、`SL_TEST_UI_SPLIT`、`SL_VEH_MV`

## 其他字段

包括诊断、兼容、画质、启动设置和未明确归属的符号，暂不作为独立性能收益计数。

`ALLOW_CLIP_CURSOR`、`ALLOW_RESHADE_WITH_SL`、`AUDIO_BG_MUTE`、`AUDIO_DIAG`、`AUDIO_GLOBAL`、`CINE_LOCKSTEP`、`CINE_RAIL`、`CMDLINE`、`CMD_FILE`、`COM_LOG`、`DISABLE_PROFILER`、`FALLBACK_HARDFAIL`、`FALLBACK_WHITELIST`、`FILE_LOG`、`GAME_DATA_DIR`、`HARDFAIL_DIR`、`HARDFAIL_INJECT`、`HARDFAIL_INJECT_FRAME`、`HARDFAIL_OBSERVE_LOG`、`HARDFAIL_SCENARIO`、`HARDFAIL_SCENARIO_FILE`、`HIDE_HUD`、`ISOLATE_MUTEX`、`JIT_FULL_FLUSH`、`KEEP_ACTIVE`、`KEEP_SNAP_PREFS`、`MOTION_BLUR`、`MSG_LOG`、`MUTE_AUDIO`、`NO_SCC_SEED`、`OPCODE_MODES`、`PROFILE_OUT`、`R09B_TRACE_ALLOCS`、`RAW_ADAPTER_ID`、`SHADOW_BURST`、`SHADOW_INJECT`、`SHADOW_LOCKSTEP`、`SHADOW_MAX_SAMPLES`、`SHADOW_MISMATCH_DIR`、`SHADOW_ON_MISMATCH`、`SHADOW_QUIESCE_US`、`SHADOW_REPORT_OUT`、`SHADOW_SAMPLE_EVERY`、`SHADOW_TARGET`、`SHADOW_VERIFY`、`SHOT_DIR`、`SHOT_EVERY`、`SHOW_CONSOLE`、`STATUS_FILE`、`T10_1_HOST_PROF`、`T10_1_TRACE`、`T10_1_TRACE_OUT`、`T10_2`、`T10_2_CHECK_NAN`、`T10_2_DLL_DIR`、`T10_2_TOD_HOUR`、`T10_2_TOD_RATE`、`T10_3`、`T10_3_V3_DETACH_INSTALLED__`、`T10_3_W1_P`、`T10_3_W4_F`、`T10_3_W4_I`、`T10_3_W4_W`、`T10_LEGACY_EAW_ATAN2`、`T10_LEGACY_GL_NEAR_PLANE`、`T10_LEGACY_PIXMAN_SWAP`、`T11_DEBUG`、`T11_PRESET`、`T12_1_109_INJECTED`、`T12_1_INJECTED`、`T12_1_UI_PATCHES`、`T12_EDITION`、`T12_EDITION__`、`T12_MODE`、`T12_MODE__`、`T12_ORACLE_LOG`、`T12_UI_PATCH_DIR`、`UC_HIST`、`URI_LOG`、`VEH_LOG`、`VIRTUAL_INPUT`、`VISUAL_PROFILE`、`VISUAL_STYLE`、`VIZ_MODE`、`VKCAP_GATE_FILE`、`WALL_MS`

## 25-EA · SCP-90 至 SCP-93 联测

SDK 71c81cfb，运行库 04baf112、5f14f57c，Dawn ddfbb49。DLL SHA-256 为 `2070DFBD1A02FF396D2142812196E0DDEACA75077554DBBA8CE561DD875B2D3E`。保留 24-EA，合入 #42。四卡开发中。

| 卡片 | 已接入并通过离线检查 | 尚未验证或覆盖 |
|---|---|---|
| SCP-90 | 已校正的数值快照跨帧移交，布局变化重采，128 帧及退出重启回放 | 原生规则和事务提交仍由主线程执行 |
| SCP-91 | 双向路口共享出口代价，逐位比较与堆顺序一致，单行反转回退 | 跨路口请求批次与队列尾延迟 |
| SCP-92 | 复用交通分配的商和余数，碰撞与有符号极值回放 | 整体运输周期与车道策略 |
| SCP-93 | 按负载与核数划分 1 至 4 个工作分片，80 万条合成贡献的汇总完全一致。OPENSCP_CITY_WORKERS 可限制上限 | 真实大城主线程等待和内存峰值 |

SDK 29 项、D3D9 75 个变体、离线配置 63/44/21/41、启动器副本切换 25→25→24→25 通过。仅用户启动游戏验收。下一批 SCP-94 至 SCP-97 合并测试。

## SDK 26 · SCP-94 至 SCP-97 离线进展

SDK 03ef4dab，运行库 ae0bb43b。Win32 独立构建 DLL SHA-256 `B2D32A26C6E0842136FF1346626EC27A1BB1FC0C0944FAFB6D703B72B0415F55`。SDK 资源测试 30 项、独立代理和加载回放、D3D9 75 个材质变体（含 PR #42 水面反射）通过。未替换 25-EA，未启动游戏。

- SCP-94 道路与路口本地命中先核对已绑定材质组。材质变化时不写入缓存顶点，交回原生成器。跨进程持久化与修路失效预算仍待实现。
- SCP-95 扩展槽遇到原生或扩展槽在途的同一纹理时保留队首，原生消费逻辑不变。覆盖提交失败、阶段 2/4/6 预算、512 轮及 160 ms 截止条件。
- SCP-96 两个窗口连续覆盖请求时复用缓存尾段。回放三种跨界四字节读均未增加底层读取，缺口仍走原读取。压缩写出策略未改。
- SCP-97 射线判定按 16 条边筛选跨越点，密集交叉沿用标量顺序。覆盖重复点、跨块、非数值坐标、零长线段与重叠输出回退。

进城耗时和画面仍待用户实机验证，未计入性能收益。

### 26-EA 启动包

Dawn 72f9e66。已在 EA 安装根目录放置 Start-26-EA.exe、Dawn-26-EA.exe、Restore-25-EA.exe，逐文件核验 SHA-256 并登记 test-archive/MANIFEST.md。现用 25-EA 未切换。独立副本 26→26→25→26 通过，核对四处 DLL 引用、清单摘要、配置版本、重复切换无新增归档及启动器配对。未启动游戏。DW-10 仍在 backlog，提交验收被看板拒绝。

## 27-EA · SCP-98 至 SCP-101

SDK 2d043b46，运行库 c8ce80f3，Dawn dcaba01。DLL SHA-256 `24BA436345D2D263F90019B806C93824F46FFDE258D8F04E93CEBC933292CE2D`。本轮继续迁移 SimCity64 的性能策略，EA 仍使用 Win32 运行库。

| 项目 | 本轮离线证据 | 未覆盖 |
|---|---|---|
| SCP-98 | SDK visual 回放按行人、车辆、灯光、群组独立取样。沿用姿态插值，暂停保留相机，跳帧只取最新一次。6 项 playback 测试通过 | 游戏对象分类和生命周期映射未接入 |
| SCP-99 | 运行库按渲染器保存至多四组投影输入和发布常量。两组交替 24 次刷新 2＋3 次。平移、旋转、投影、光向、常量和场景变化均刷新 | 不能据此认定独立级联或辅助通道已接入，日夜需实测 |
| SCP-100 | 运行库在现有锁内合并多掩码粒子。168 个四边形、6 种切分，含填零的输出与单源逐字节一致 | 未跨锁合并上传，未新增动态顶点缓冲缓存 |
| SCP-101 | SDK 远景细节策略保护近景、选中和未知轮廓。合成 16 m 地块缩放回放，2048 m 预定 AO 数 102→128→102，8192 m 为 150→238→150 | 未接入游戏建筑和地形提交，非实测 GPU 调用数 |

独立代理、Win32 回放及 D3D9 75 个材质变体通过，未修改水面反射。副本 27→27→26→27 通过，已核对启动器配对、配置、清单和重复切换。Start-27-EA、Dawn-27-EA、Restore-26-EA 已放置并登记台账，现用 26-EA 保留。DW-11 看板拒绝提交验收。未启动游戏，未测实机性能。

## 28-EA · SCP-102 至 SCP-105

SDK 618b2a15、cf9132a6，运行库 9177158a，Dawn a8f463c。Win32 DLL SHA-256 `87C930ED1392C0015C71586A6C5909AF999269A033CE749C74474776C6030411`。保留系统 D3D9，不启用 DXVK 和帧率工具。

- SCP-102 增加雾、光照和纹理级常量去重。独立设备复现 BeginStateBlock 在原表恢复入口，导致录制状态未退出。仅当入口匹配已记录原函数才重新绑定。重复录制、应用、重置、目标切换和稀疏常量回读通过。合成标量测试 80 万次请求提交 10 万次。
- SCP-103 水面默认沿用 14+4+1 深度读取，只有进程显式设置 OPENSCP_WATER_SSR=compact 才缩为 14+2+1。两档各 75 个材质变体的设备创建、绑定和错误输入检查通过，默认档逐字节比较原路径。未改后处理通道数量，未测实机覆盖率。
- SCP-104 进程内 CPU 字节码缓存按完整输入和档位匹配，最多 128 条、1 MiB 数据。可用虚拟空间低于 256 MiB 时降至 128 KiB，低于 128 MiB 时释放并直编。未缓存 GPU 句柄或持久化跨版本数据。x86 资源测试 31 项通过。
- SCP-105 独立 SDK 渲染器在至少四个可用逻辑核、4096 批次时并行准备可见范围，按原序提交。4097 批次两帧与串行一致。独立渲染测试 63 项通过，默认忽略本机道路夹具 1 项。未接入零售游戏的场景提交。

副本 28→28→27→28、启动器配对和配置哈希通过。Start-28-EA、Dawn-28-EA、Restore-27-EA 已核验并登记，现用 27-EA 保留。未启动游戏，EA 权限助手超时是否恢复及实际帧率待实机确认。DW-12 看板拒绝提交验收。

## 29-EA · 2026-12-23

运行库 682746ec，SDK d3563c9b，Dawn 0c051ea。x86 DLL SHA-256 为 60f04164c3bc77861ddb1334c86055301eaca268ab79b8c28e8f15b273b1ea79。系统 D3D9 与默认水面路径不变。

- SCP-106 SDK 按预算只读校验城市预览，按版本、身份和校验值区分数据。尚未接入游戏换城或恢复模拟。
- SCP-107 加载时若有输入等待，跳过额外处理轮次，保留常规处理，不消费消息，不迁移 WebKit 线程。
- SCP-108 大块直读后允许绝对定位复用保留的索引页。SDK 可选缓存重新读取源数据，压缩内容与解码长度一致才复用。尚未实现增量写包。
- SCP-109 离线检查 SimCity64.exe（SHA-256 8d38d457c22053a215a3ab37dafacbfc1aa17e83bc78484b252a8de326b8ed4c）。下表是 SC2013_T10_ 字符串的 RIP 相对 LEA 指令 RVA，未证明执行线程、程序内部默认值或 x86 等价性。

| 后缀与示例 RVA（十六进制） | Compat / RTX 脚本未指定时 | 本批处理 |
|---|---|---|
| NATIVE 23c53148、S03 30e15、S04 23b809dd | 0 | 保持关闭，不推断 UI 归属 |
| J01 23aa7954、P05 23b8ba20、1_V4_HOT 2bde7dc4、1_NATIVE_SIM 244f6c34、1_FAST_STALLS 244fe184 | 1 | 暂缓移植，未确认 x86 收益 |
| C03_FCW_FIX 7ac4935、NATIVE_LAYERS 23c5325d、NATIVE_STANDBY 23c539a8 | 未设置 | 保留原生路径，不改浮点环境 |
| P05_PROBE 23b8ba59、P05_PROBE_OUT 23b8bac8、P05_STATS 23b8ba92、P05_STATS_OUT 23b8bb0d | 未设置 | 排除诊断开关 |

33 项 SDK 资源测试、x86 独立测试、两档各 75 个材质变体以及副本 29→29→28→29、配置和启动配对通过。Start-29-EA、Dawn-29-EA、Restore-28-EA 已核验登记，现用 28-EA 保留。未启动游戏，平台启动、输入响应及换城表现待实机验证。SCP-89 至 109 已回读为 doing。DW-13 已创建，领取返回 INVALID_TRANSITION，提交返回 FORBIDDEN。

### EA 联测交付前检查（29-EA 后）

每批交付前及平台报错后运行 `./scripts/check_ea_handoff.ps1`。仅回读本机 EA 服务日志及进程状态。游戏运行时推迟切换，若上次助手尚未结束，最多等 25 秒，仍占用则暂缓重试。不连续点击，不自行启动游戏或结束进程。历史超时不预测下一次启动。EA app 重开后先等登录完成，再由用户单次启动。

12 月 23 日本机 21:35:04 的 EAGEP 在 3453 ms 连上，22:03:11 和 22:03:28 分别在 3541/3507 ms 被后台服务判超时，4169/4872 ms 才连上。EAGEP 日志中两个 PID 16100、11772 都等不到游戏启动请求。上次助手在第二次重试后才退出。成功与失败均有约 2 秒的 Statsig 请求失败，单凭这条不能判定原因。平台交接超时应单独记录，不能据此回退渲染后端或宣称游戏内回归。检查不改 EA 超时，也无法保证下一次及时连接。

## 30-EA · SCP-112 · P0 单独联测

2026-12-23 用户确定按 P0、P1、P2 顺序补齐，前一阶段留下未接入项时不得推进下一阶段。最新范围改为 P0 独立交付，暂停 P1、P2。保持系统 D3D9，现用 29-EA 不替换。文首统计为初始盘点，以下记录本轮代码证据。

| 卡片 | 实际路径与独立验证 | 仍需确认 |
|---|---|---|
| SCP-90 | 6135d36e。在已有模拟入口按 005D0110 的 x87 中间精度和 SSE 取整预计算规则周期。主线程按 tick 复核代数、浮点控制、系数、地址重叠后提交，失败走原函数。连续 128 tick、变参、重载、暂停、退出和四组回调线程测试通过。 | 真实城市命中及收益。四组有副作用的原生回调保持原顺序。 |
| SCP-91 | f3db43ab。89F480 每八次迭代最多合取八个路口的只读邻接关系，复核边链和版本。堆与动态成本逐次按原序决定。两路口、断链、单行、倒向及修路回放通过。 | 未证明整批独立起终点求解或实城队列尾延迟。 |
| SCP-92 | f0c541df。7240A0 的运输分配按 24 字节记录保留原始余数位置，按方向提交差额。1200 组分配、拥堵及删除回放。 | 12ac7b1b 已接入预选和三车道换道，见下文。 |
| SCP-93 | f32465a9。沿用已有按负载、核数及上限划分并行工作的入口。80 万条合成贡献、128 帧、1/2/4 工人逐桶一致，四工人额外归并数组为 3084 字节（257 桶）。 | 合成记录数不代表人口。未取得真实主线程等待、总峰值或 P02 全部发射语义。 |
| SCP-94 | c8fdc76c、ce885dd6。只读城市 egb 的文件身份、几何及已绑定材质共同形成缓存键。只持久化摘要、长度、顶点及索引。512 槽，每槽至多 64 KiB，每次绑定至多写入 8 MiB。独立进程写读、损坏拒读、换存档、索引、材质和道具回退通过。 | 两进程使用合成键；真实存档读取顺序、跨重启命中率及修路预算未实测。 |
| SCP-95 | 2cdc0c18。2/4/6 阶段、250 ms 预算分支、512 次及 160 ms 上限沿用。拿到纹理锁后复核截止时间，覆盖计时回绕。重复任务、满槽和输入回退通过。 | 未测冷热进城时长。 |
| SCP-96 | 2cdc0c18。跨双窗口请求超出第二窗口末尾时只向底层请求缺少的尾部，短读与 EOF 对拍通过。 | 压缩写出仍由原生流负责。O3_COMP 字符串引用 RVA 23C05A04 不足以证明写出语义。 |
| SCP-97 | b35b72d5。射线裁剪每组 32 条边，保留跨组前驱点。覆盖到 65536 边、退化线段及别名回退。 | 未统计实城跳过块数。 |

### SCP-92 前期阻塞记录（已恢复开发）

SimCity64.exe SHA-256 为 8d38d457c22053a215a3ab37dafacbfc1aa17e83bc78484b252a8de326b8ed4c。离线 x86 参照 clean_oep_memory_v1.bin SHA-256 为 066813757aff45e0615db22398f4cc0d728971a33c26a3999128be7523943b66。EA 主程序 SHA-256 为 4e5f136a7bf58a52c4b97ed9c9a615a118d4a696e13aa8caa6a0a51fd4516d35。

- Compat 和 RTX 脚本在 glassbox64.dll 存在时默认启用 SC2013_T12_LANE_BALANCE。64 位 RVA 24A12398 读开关，24A1B7E0 至 24A1CEA8 处理客体入口 00734B80，检查表 00D26B84 及 CarTraffic 54ABDF8C。
- RVA 24A1CAE8、24A1CC2D、24A1CCF4、24A1CD84 通过 24A13580 分发至 00731DC0、006C6810、0072E6D0 和 00720FF0 / 00721050。此处还涉及翻译器线程状态。已有 007240A0 的运输差额参数不含当前车辆的车道、进入决策和回滚状态。
- 现有交通汇总回执不含三车道逐车生成、入道、否决及延迟前后序列。下一步在离线资料中核对以上四处参数、顺序及回滚，取得可验证的车辆级对照前保持原生车道逻辑。不得用总流量相等代替队列等价。
- 看板 SCP-92 为 blocked v4。SCP-112 已登记，backlog v1 领取返回 INVALID_TRANSITION。未提交阶段验收。

最后回归 2cdb8906、fc0a3a9f。运力回调中删路会取消失效工作。x86 资源 34 项、磁盘夹具、独立运行库、两档各 75 个材质变体通过。EA 离线四地图、原版和故意失配分别为 63、44、21 个准备项，前两项断言时钟和交通入口选中，改动函数体时校验拒绝。内部中间产物 SHA-256 为 0C2645478A2DD7FB8797D8D0A51A72ED4A19FC1C48C6A03C809E56565F002192，未部署，未启动游戏。

### 30-EA 最终联测记录 · 2026-12-23

- 12ac7b1b。EA 的 00720A60 选道与 00734B80 换道分别对应 64 位 24A1A780 与 24A1B7E0。先执行原生函数，保留原生转向与碰撞约束。OPENSCP_LANE_BALANCE=0 同时关闭两个适配入口。构建脚本现在拒绝任何非零测试退出码。
- 7 组模拟输入使用相同的引擎服务替身，换道阶段、目标与标志位和离线 64 位样本一致。独立 x86 测试另覆盖跨线占道、三车竞争、预留消费、转向与改路失效。预留只保留数值身份，消费、替换或路网换代时清除。车辆突然消失时可能残留预留，未证明整城队列和 64 位逐车等价。
- P02A 的 23B20488 指向暂停特效快路径，不能据此认定城市汇总语义。O3_COMP 在 23C05A25 和 23C05ECA 置位、清除掩码 0x04，默认掩码 0x1F。保留原生压缩写出。路口共享邻接数据，动态成本和堆仍按原序执行。
- 最终运行库 SHA-256 为 3442B4E6E547119ECC718B2D16449AD959166D023297B4F13A2949E60E5C319A。离线四地图、原版、函数体失配分别准备 65、46、21 项。关闭车道策略为 63 项。两档各 75 个材质变体和水面 SSR 离线通过。
- Dawn a1427c6。副本切换 30 → 30 → 29 → 30，四处配置引用、菜单资源及二进制配对通过。Start-30-EA.exe、Dawn-30-EA.exe、Restore-29-EA.exe 已核对哈希并登记在 D:/real-ea/SimCity/test-archive/MANIFEST.md。活动 29-EA 未换，系统 D3D9 不变。
- 用户冷启动后先看主菜单，卡住即停止。正常再验证进城、暂停和加速、三车道拥堵、修路与重载。尚未实测 EA 启动、城市性能和画面。P0 验收前不进入 P1。
- 看板 SCP-90 至 SCP-97、SCP-112 与 DW-14 已提交验收。

## 31-EA · P0 复核与 EA 启动恢复 · SCP-113 / DW-15

- 34a11b16 在下一辆车选道前按目标有向路段检查预留。只通过当前车辆表重新取得对象，车辆移除、换道、转向或改线后清掉旧预留。当前路段找不到车辆 ID 时不保存预留。独立 x86 回放及 EA 离线 65/46/21、两档各 75 个材质变体通过。实城行为和新增查询开销待验证。
- SDK fd0efb5f。sc-launch 的两条 spawn 路径在执行前按 EA 主程序 SHA-256 匹配。已停止则启动，当前服务同一路径最近一次助手超时或客户端持续断开才尝试一次重启。服务重连轮询最多 30 秒。游戏或助手忙时不干预，正常服务不重启。系统网络、渲染后端和存档不变。
- Dawn 47feec7、b08fc60 使用同一份 SDK 模块，覆盖主菜单、城市、提权分支。未发布到公共仓库。第三方需要更新 SDK，自行构造 Command 或使用 ShellExecute 时需在派发前调用 ea::prepare 并持有返回值。共享服务重启可能影响其他 EA 任务。
- SDK 39 项与 3 个文档示例、Dawn 6 项、两次超时两次正常日志回放、当前服务检查、并发互斥和中英文提示通过。副本切换 31→31→30→31 通过。运行库 SHA-256 为 4474EE95CB2E89C23B91C87FD62531C4B9E38E7DE9FA586F6FFA0B5237644D26。三个文件已验哈希并登记 EA 台账，现用 30-EA 未切换。未制造真实服务故障，未启动游戏，无法保证新一轮 EAGEP 一定及时连接。


## 2026-12-24 · P0 实接复核 · SCP-114、SCP-115

31-EA 用户联测期间只构建离线副本。23:52:46 的现用 DLL 和 31-EA 同哈希，已有回执显示系统 D3D9、准备 65 项并安装。随后观察到 173 个新几何缓存文件，仅支持写入发生，不能推断命中率、每个入口执行或性能。未部署下列改动，P0 未验收，P1 未开始。

| 项目 | EA 路径及本轮证据 |
|---|---|
| M01 | 5E9B90 → 5E54D0、5D0110。dd325e3b 将规则时钟与汇总有效性分离。汇总输入损坏时保留原生汇总。主线程持有规则副作用，未证明全部规则可异步执行。 |
| M02 | 89F480 → 89F5E0 → 89F020。dd325e3b 补小图和冷载邻接批读，e1b8b667 取消路口回调后同 ID 换路的旧松弛。开发版 SC/cTransportTraffic/UpdatePathPools.c 第 23–43 行轮换路径池，EA 静态虚表 D26B44、D26B48 确认两个目标。单堆最多八项预取不证明多池整批求解。SCP-115 跟踪 EA 上层派发、逐请求顺序及尾延迟，未套用开发版预算。 |
| M03 | 7240A0、720A60、734B80。容量查询后核对完整道路版本，删除后同号重建时取消双向旧需求。仍待实城拥堵及连续修路。 |
| M04 | 5DE850 与模拟提交路径。80 万条合成记录经提交、工作线程和主线程校正，另有 1/2/4 工人确定性测试。记录数不代表实城人口。 |
| M05 | 8E9260、8076D0、809BB0。SDK c8111c7d 和 e6a420eb 同步隔离两级内存缓存与磁盘，拒绝跨城迟到写入。只读两个真实存档的文件标识，合成几何 A → B → A、跨进程读回通过。 |
| M06 | 416CD0、45BF60、4FB0F0。原生锁失败或地形退出不再消费队列，未取得的锁不释放。 |
| M07 | 8E9260、8E9630、503910、503A10 等八处文件与解压入口已核对，保留原生压缩写出。 |
| M08 | 8B8720、51E550、51F1D0 的采样、包含及裁剪入口与回退已核对。 |

e6a420eb 的独立测试逐项检查 42 处跳转及 3 个原生地址。最终离线 DLL SHA-256 为 65BE0B8D346DECDFA3FB38EB3B0807BC9D5F55E6029DEDD27FE8F9C04173AB24。桥接 3 项、四地图/原版配置/故意失配/关闭车道策略分别 65/46/21/63，水面 SSR 与两档各 75 个变体通过。独立绘制测试早期一次 sdk_draw_test.cpp:234 断言失败，31-EA 和修订版随后各三次通过，最终重建也通过，原因未定。仍缺新版用户实机、2K/8K 冷热载入、模拟吞吐、帧时间和内存对照。


## 32-EA · 2026-12-24 · SCP-115 / SCP-116 / DW-16

- 9fc09e84。EA 83E654 调用 83B630，与开发版 SC/cTransportTraffic/UpdatePathPools.c 第 23–43 行的两池预算一致。保留 +B8 选池、+130 游标、+88 强制标记、+A4 更新容量和池虚表 +8 的 1000 次传播预算。D26B98 指向 7203A0 全量遍历，每块四池，步长 108h。两条路径按原序在模拟线程运行，各池独立堆和动态成本，同批只复用经逐边复核的数字邻接。检查两个完整函数摘要、调用点与虚表，布局不符保留原生路径。
- 合成五池跨块、同成本出队、逐池节点及事件顺序、强制跳过、空池、绕回、路网换代中断与回退通过。EA 离线四地图、原版配置、失配、关闭车道策略分别 67/48/21/65。80 万条记录、A → B → A、水面 SSR 及两档各 75 个变体通过。独立 D3D9 测试一次在 sdk_draw_test.cpp:234 失败，最终构建与 31/32 两版各三次单独复跑通过，原因未确定。
- Dawn 96c41bd。复用 31 的启动程序和服务检查，隔离副本 32 → 32 → 31 → 32 通过。Start-32-EA.exe、Dawn-32-EA.exe、Restore-31-EA.exe 已验哈希并登记。运行库 SHA-256 为 387980DA289124711789249D5F75E41A00A8ECEB91F821417924C04816300D49。现用 31-EA 未改，系统 D3D9 不变。SCP-115 和 DW-16 在 backlog，领取和提交被拒，联测记录见 SCP-116。实城行为、队列尾延迟及 2K/8K 性能尚未验收，P1 未开始。

### 32-EA 启动修正 · DW-17

用户切到 32 后 Dawn 连续三次拒绝启动。首发误用 31 的 Dawn，内置 DAWN_INTERNAL_X86_PAIR 仍指向 4474EE95。Dawn a25bb5f 增加正反向打包配对检查，旧组合已验证会被拒。按 387980DA 重新编译并替换 Dawn 和 Start，归档及哈希见 EA 台账。已安装配对与隔离副本 32→32→31→32 通过。现用 32 运行库未改，等待用户启动。

### 32-EA 用户测试期间的 P0 复核 · SCP-117

2026-12-24 00:23:49 的既有回执显示 active、hooksInstalled、67 项、系统 D3D9、4 张地图。实装与 32-EA 构建 SHA-256 同为 387980DA289124711789249D5F75E41A00A8ECEB91F821417924C04816300D49。只证明完成加载。以下改动未部署。

- M01/M04 核对 5E9C7C 的直接调用与 5E9C81 返回位置。独立队列和 128 帧 × 80 万行 × 1/2/4 工人通过，原生事务及规则回调仍由主线程持有。
- M02/M03 51da7e1c。旧测试手动递增地形版本，未覆盖 89FFB0 道路数组发生变化但地形未变的情况。新增独立路网版本，常规和全量池通过扩缩适配器验证中断。重复同尺寸不变，换址/扩缩使邻接、需求和车道预留失效。同尺寸原地编辑仍依靠道路标记及逐边复核。
- M05/M07 28dfaba2。成功只读打开 EGB 但允许写共享或不能使用预读时撤销上次存档绑定。文件标识配合合成几何 A → 共享读 B → 独占读 B → A 通过。
- M06/M08 帧泵返回 41B695、纹理锁失败退出、曲线八点调用与裁剪入口已核。离线测试按 22 处直接调用和 22 处表项核对 44 个入口，再验证适配目标和回退，四配置 67/48/21/65 通过。
- 离线 DLL 9EE64C23A7BB9DE47FA1CDD2F816743B61E9ECB713B41FABC45CDD5D11917B5C。独立 D3D9 测试第 234 行断言再现，同一测试程序随后三次通过，含 SSR 两档各 75 变体。原因未定。尚无这两项修复的实城证据或 2K/8K 性能对照，不进入 P1。

## 合并验收 · 第六组兼容性结论 · SCP-110 / SCP-111

2026-12-24。按现有主机和 v5.6.1 随附文件判断。读取 PE 头 e_lfanew + 4 的 Machine。EA SimCity.exe、现用代理 d3d9.dll 为 014C，参考包 bin 中 20 个 DLL 均为 8664。没有把这些 DLL 装进 EA，也没有执行参考启动脚本。以下排除结论只适用于当前随附二进制与系统 D3D9 约束。

| 能力 | 当前证据及所缺接口 | 本次结论 |
|---|---|---|
| Vulkan 世界、界面及管线缓存 | sc2013_vk_world.dll、sc2013_ui_vk_backend.dll 和参考包 d3d9.dll 均为 x64。现有 x86 入口转交 D3D9 设备。没有兼容的世界与 UI 交换链、提交同步或管线缓存接口。 | 保留系统转发，隔离 Vulkan 管线数据。没有尝试装载异架构库。 |
| DLSS、DLAA | sc2013_sl_shim、sl.interposer、sl.dlss 和 nvngx_dlss 为 x64。未建立同帧运动矢量、深度、抖动参数和无 UI 颜色输入的 x86 接口。 | 不启用，不用通用锐化冒充超分。 |
| 多帧生成 | sl.dlss_g、nvngx_dlssg 为 x64，缺少带帧标识的 UI 独立合成、呈现节奏和交换链所有权。 | 不启用，生成帧不计入模拟推进。 |
| Reflex、HDR | sl.reflex、sl.pcl 为 x64，未建立游戏低延迟标记、显示链色彩空间和 UI 亮度契约。 | 不改驱动、系统 HDR、限帧或后端，不推断硬件能力。 |

Compat / RTX 脚本的缺省 VK_PRESENT 分别为 0 / 1，DLSS_AA 为 0 / 1，REFLEX 为 0 / 2，DLSS_MFG 均为 0，HDR 均 off。环境及配置可覆盖这些缺省值。现有 proxy.cpp 对未配置且无外部库、无效名称、加载失败、递归和缺少导出分别保留系统路径。proxy_smoke.cpp 离线覆盖 23 个导出、系统转发、兼容转发和递归保护。没有实测 Vulkan、DLSS 或帧生成收益。

## 合并回归与剩余工作 · 2026-12-24 · SCP-118

后续以六组为核对范围，合并交付。单卡提交验收只登记证据，不要求玩家逐卡测试。保留系统 D3D9 和 32-EA。离线候选 SHA-256 为 7338EB109D25E83BF6A7F4ECBE894605C6114A9300B73B2682D5DF54EB6ECC76。尚未部署。

| 组 | 已完成的可复查工作 | 仍然缺少 |
|---|---|---|
| 1 · SCP-90–93 | SCP-117 已提交，常规和全量路径池、实际扩缩失效、80 万条记录和 1/2/4 工人回放通过 | 真实模拟吞吐和分位延迟。原生 UI、事务与有副作用规则留在主线程 |
| 2 · SCP-94–97 | e7ab952e 四边形交点并行算，非默认浮点配置回原路径。双窗口间延后定位，跨城绑定与 16 槽纹理通过 | 实际换城缓存命中和进城首图、可操作时间 |
| 3 · SCP-98–101 | 404cca09 对 15 个有序阈值的粒子用向量比较，其他布局沿用原算法。阴影输入变化和透明顺序回归通过 | 行人和车辆插值、完整辅助通道分频、跨锁上传、LOD 和 AO 可见性接入 |
| 4 · SCP-102–105 | 7cd2b408 修复状态块结束后 Windows apphelp 交回系统 D3D9 时的去重失效，保留未知提供者。增加 14 项状态。SDK 916f161b 按同一份材质表预筛长度，命中刷新缓存顺序。两档各 75 个变体通过 | 整通道去重、显存驻留、多线程场景可见集发布 |
| 5 · SCP-106–109 | f3388f02 仅 EA 额外纹理轮次在锁忙时立即让出，原生同步等待不变。真实包索引切换已对照 | 可交互城市常驻、完整 UI 合成、增量写包及未归类调度项的等价性 |
| 6 · SCP-110–111 | 9daabf24 已提交架构评估，随附 x64 组件不适用于当前 x86 进程 | 维持系统 D3D9，未启用替代后端 |

dcd7febd 在 build-sdk.ps1 增加 -EaImage 与 -SavePair，配合 -FixtureRoot、-Bridge、-RecipeDirectory 和 OPENSCP_MATERIAL_FIXTURE 一次完成离线回归。四配置分别为 67/48/21/65，44 处来路和目标校验通过。单独验证 12 个新路径设备进程，最终合并构建再验 4 次。SDK 材质 6 项、桥接 3 项通过。构建时取自本地只读样本，不启动游戏。

最终构建的独立运行与四配置共五轮，每轮 262144 次，分别取耗时中位数。四边形判断 10.052 → 2.938 ms，粒子方向 10.250 → 2.891 ms。前者另有 65536 组边界对照，后者对照相同方向与重复阈值。计算内核计时受系统负载影响，不能换算游戏帧率。SimCity_Game.package 和 SimCityDataEP1.package 各自两个缓存窗口预热后，2048 次索引与数据切换不增加底层读取和定位。每包另有 261 次跨窗、随机、直读和尾部对拍。未测完整读档加速比例。

## SCP-118 / SCP-119 · 合并回放与 33-EA 出包状态 · 2026-12-24

保留 32-EA 和系统 D3D9。离线构建 SHA-256 为 BC02BF6C9BD5CADE0F9184F43F78CBD66C0F9956194F5D41779888765350EB5D。未部署、未打 33-EA，未启动游戏。下表更新前文相应部分。

| 范围 | 本批游戏代码和离线证据 | 仍待完成或确认 |
|---|---|---|
| SCP-98 | 97ba0d59 对照 cGraphicsGame 的普通交通和车辆刹车回调，EA 67FD57、67FE18 仅在姿态、相关旋转和颜色一致时省去重复提交。回放跳过 2048 次相同提交。13 个分量、RGBA、NaN、槽位替换和 8 处改码回退通过 | 普通回调覆盖多种交通对象。槽位和随机颜色无法证明跨帧实体身份。独立 SDK 的 6 项插值回放不代表已接入行人、车辆、群组和灯光时钟 |
| SCP-99 | c8cf8029 对照 cGlobalShadowRenderer::Update。79EEDF 取视口，79F41D 将第五参数转成的级联编号写到 +90。按视口长边选 6、8、12 周期，每渲染器最多四级。每档两周期内，模拟重新绑定本级输出后四级分别刷新 2、3、3、3 次。相机、逆矩阵、裁剪面、视口、日照、前级视锥或已发布值变化立即失效 | 未确认辅助通道刷新及实机日夜残影。跨级共享输出被改写时保留原更新，不能据离线次数推算游戏节省 |
| SCP-100 | 5a1ae54f 配合 SDK b223bed2 在同一任务内跨已有锁区展开粒子，168 个切分点逐字节对照，包含逆序地址、空区、续写、越界保护和无效尾区 | 未接管动态顶点缓冲创建、锁定和回收，未测 GPU 上传量 |
| SCP-103、104 | dbd2e1cb 在完成地形变体选择后复用同场景相同绑定。独立设备 256 次相同请求只提交 1 次。按进程可用虚拟空间给 64、8、0 个已编译地形变体名额。16 对样本按 16→8→0 淘汰，复验重置、懒加载和最终释放 | 仅覆盖地形着色器对象。未确认其他纹理的显存驻留和完整后处理通道去重 |
| SCP-108 | 53f8743a、870300a9 仅同一只读句柄保留最多四个区间，总池仍为 16 MiB。只对 DBPF 3.0 已知索引格式优先保留索引头。两份真实包每份 6144 次热读无追加读取或定位，32 次不同数据区读取后索引仍命中，重挂必重读。损坏头、未知版本和越界回归通过 | SDK 增量解码单独测试。游戏写包、跨挂载复用和脏块追踪没有接入 |

11c178a7 单独验证非阻塞提交遇到锁忙时不产生票号，只在独立测试需要已发布票号时重试。运行库不增加等待。原生回放连跑 7 次通过。合并构建使用原有 -EaImage、-SavePair、-FixtureRoot，另设 OPENSCP_CONTOUR_FIXTURE 指向 16 对原始及改写字节码，OPENSCP_MATERIAL_FIXTURE 指向 75 个材质样本。正常、原版地图、失配、关闭车道均衡分别准备 69、50、21、67 项。4 次独立设备测试各覆盖地形 16 对、两档各 75 个材质。SDK 开启 launch、save、visual 后资源测试 35 项，playback 6 项，x86 桥接测试 3 项通过。没有游戏 FPS 和进城耗时测量。

合并验收仍受以下条件限制。SCP-101、105 尚未建立实际建筑、地形的选中保护、遮挡和同帧透明顺序与可见集发布的映射。SCP-106 的只读预览不含模拟恢复状态，SCP-107 输入让行不接管 WebKit 合成。SCP-109 仍有只有参考程序字符串的调度项。维持 SCP-110、111 的架构评估结论，不启用替代后端。

## SCP-118 / SCP-120 · 2026-12-24 合并回归更新

SCP-118 继续进行，SCP-105、108 的离线范围已提交复核，SCP-120 记录合并结果。以下结论更新前文。保留 32-EA、系统 D3D9 及现有水面与玻璃方案。未启动游戏、未部署、未打 33-EA。离线运行库 SHA-256 为 FF468996CA6F8379F8FB85274F3CB62F3F0DDC6CB03A091E0872D8316533451A。

| 卡片 | 已接到 EA 版本运行库的代码 | 离线验证与范围 |
|---|---|---|
| 101、105 | SDK 981d4420，运行库 54c343db、11f03809。在 67FB24 和 8443E9 准备常驻与即时实例。工作线程按原浮点顺序和阈值分级，仅接收数值副本，原调用线程按原槽序提交到 C12F90。设备丢失、重置、城市变化时丢弃旧结果。 | 157204 个实例、10 种布局、1/2/4 路，覆盖稀疏槽、透明颜色及顺序、容量不足与失配。该路径源码没有新增 GPU 回读。其他队列和整场离屏呈现未计入。 |
| 100 | a4f25002 对照 DynamicVertexBufferManager 的 Allocate、Free、Lock、ReleaseResources 和 RestoreResources。EA 473F51 在四缓冲扩容时选容得下的最小空闲项，调用原分配器。保持逻辑大小、锁区、顺序和设备释放归属。 | 4 个独立设备进程各做 3 轮，每轮 32 次选择、64 次锁定、115200 字节。覆盖忙、失效、失败和重置。437580 的已见直接来路为 4CF954，尚未证明粒子生产者的全部锁走这条路径。 |
| 106 | fd66e37c 对只读且不共享写入的 .egb 压缩流按句柄映射，大小 256 KiB 至 8 MiB，可用虚拟空间至少 256 MiB，最多两个视图。关闭释放，异常回原读。 | 两份真实存档 A→B→A 全字节、1536 次区间、EOF、内存压力、关闭与回退。只识别 gzip 头，CRC、存档版本及模拟恢复仍归 EA。没有可交互状态快照。 |
| 107 | 69c4c935 在 A356D0 的城市硬件路径由 A442A0 完成一次交接，保留清屏、遮罩、材质选择和目标切换，空列表保留着色器刷新。 | 256 次命令列表、256 次空帧、清屏、2D/3D、丢目标、软件回退与 7 处版本变异。WebKit、输入和呈现线程不变，未测实际输入延迟。 |
| 108 | 29f9b79e 修复 DBPF 3.0 索引连续跨页读取复用首页导致的覆盖。对可放入两页的索引优先保留首页与完整尾页，仍用每句柄 4 窗口和全局 16 MiB。 | 真实主包 17512 条、资料片 7864 条，逐条正向读取后读 32 个分散区，再逆序读全部条目与头。对照独立句柄的每次字节和文件位置。主包额外底层读取 17513→0，资料片修复后 0。另测同句柄重挂、内容局部变化、偏移迁移、损坏标志、未知版本及越界。只读，不沿用已关闭句柄的内容。 |

使用 build-sdk.ps1 的 -EaImage、-SavePair、-FixtureRoot 及前述地形、材质夹具。正常、原版地图、版本失配、关闭车道均衡分别准备 73、54、21、71 项，P0 的 44 处来路和目标通过。4 次设备回放各覆盖 16 对地形、两档各 75 个材质，独立转发测试覆盖 23 个导出。SDK 资源 35 项，i686 桥接 4 项。各轮 101 次、三轮中位数再取中位数，262144 个坐标的 LOD 分类单路 0.2961 ms，四路 0.0955 ms。仅含分类，不含快照、提交、驱动或整帧。16384 个坐标单路更快，因此小批次不分派。

### SCP-109 参考程序的静态核对

复核上述同一份 v5.6.1 x64 EXE 的 SHA-256。下表为十六进制 RVA。脚本默认见前表，程序未设置变量时的分支另列。静态引用不能证明实际执行线程及覆盖率。

| 参考开关 | 可复核证据与处理 |
|---|---|
| J01 | 23AA7954，未设置经 23AA82F3 写 0。348FF8C1 的 t10_j01_active 模式为 noTemporalAA，348FAF06 为 j01_taa_fix。保留 EA 抗锯齿设置。 |
| P05、PROBE、STATS 及 OUT | 23B8BA20，未设置经 23B8BD10 清零。349133FD 含帧统计，34913689 为 dual_frame 并记录 spans 和 chunk_bytes。只排除探测、日志和输出开关，尚无依据把主开关的命令抑制直接用于 EA。 |
| NATIVE、NATIVE_STANDBY、NATIVE_LAYERS | 23C53148，缺省检查备用模式 23C539A8。23C5325D 查层掩码，未设置经 23C53DE5 取 0x7F。相邻配置有 R16_SKIP_READBACK、DECOUPLED_OFFSCREEN 和 SUPPRESS_D3D9。保留 D3D9，不启用替代呈现。 |
| 1_V4_HOT、1_NATIVE_SIM | 2BDE7DC4 和 244F6C34 均识别单字符 1。23CE3F20 按开关在两个译后目标间跳转，244F6E17 以原地址选择模拟分支。x86 无需 x64 地址分派，分支内部的具体优化仍须按各模块核实。 |
| 1_FAST_STALLS、C03_FCW_FIX | 244FE184 识别单字符 1，写入 39197248，未确认间接使用点。7AC4935 未设置取 0，7AC4050 进入线程局部状态选择。保留 EA 等待和浮点环境，不据名称调整。 |
| S03、S04 | 34900480 记录呈现、回退及重建误差，23B80A60 关联 S03，34912848 有地形导出和鼠标命令。无法据此认定这些开关只属于 WebKit，不启用输入模拟或诊断。 |

### 尚未满足的合并交付条件

- SCP-98 的 cTransportTraffic::UpdateAgentTransforms 把可复用的交易索引传给回调。cGraphicsGame::UpdateTransports 仅用处理器 1420550028 区分带刹车回调，普通回调仍混合其他交通类型。缺少跨帧身份、销毁代际及行人分类，不能只按槽号给两帧做插值。灯光开关和刹车事件仍由原回调处理。
- SCP-99、100、101 仍需核实辅助通道各自的脏状态、粒子上游锁合并、建筑与地形的屏幕面积、AO 以及选中轮廓保护。SCP-103、104 未建立全部后处理读写依赖和非地形资源换版失效。缺少这些信息时不能跳过绘制或延长资源寿命。
- SCP-106、107、109 未确认城市模拟对象恢复生命周期、真实输入与呈现延迟、P05 抑制及 FAST_STALLS 的消费端。SCP-108 已覆盖只读验收范围，未接管游戏增量写入。SCP-110、111 保留兼容性评估。没有游戏内首图、可操作时间、FPS 或真实画面验收数据。
