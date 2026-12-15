# Astra 研究包与 SDK 的适用边界

来源为用户提供的 SC2013Recomp_Astra_TechPack_20261216.zip，SHA-256 为 0082fb4f93974852648a11a7d16489db393ec94855f5385a10c53ba3deab6425。只读静态评审，未执行脚本、编译源码或分发附件。以下按包内顺序从 0 编号，覆盖全部 69 项。MANIFEST 所列 68 项逐项核对 SHA-256 前 16 位。报告实测、设计目标和源码存在分别看待。

| 序号 | 文件或同组实现 | 对 [Dawn 方案](DAWN-PERFORMANCE.md) 的影响 |
|---|---|---|
| 0–2 | dxvk.conf、Play_SimCity64.cmd、总指南 | 命令脚本固定重编译产物与候选路径，环境开关依赖程序主动读取。保留单次选择思路，取消固定目录和 DLL 前提。两份 DXVK 配置相同，不重复叠加 |
| 3–6 | L-01、L-02、L-02b 设计及报告 | 常驻恢复、平台期推进、局部热函数分别计时。先证明真实消费，再谈缓存。道路注册副作用必须纳入对照 |
| 7–9 | L-03、L-04、U-04 | 预览交接、进入决策和交互延迟分开。脚本默认关闭 L-03/04。记录首画面、点击反馈、面板完成和可操作时间 |
| 10–12 | enter_policy.c/h、fastload.h | 借鉴显式决策表、预算与按项开关。将恢复条件改为本次会话能力，不继承固定 ABI |
| 13–17 | fastload_clip、hooks、io、l02b.c/h | 裁剪按位核对。按句柄预读依赖读写位置、失效及错误语义。宿主预读只能影响系统缓存，不具备同等语义 |
| 18–21 | fastload_texring、zstream、geom_cache.h、geom_cache_v3 | 纹理提交和发布需配平，压缩流校验边界及字节，几何校验道具和纹理。三者均需游戏内消费者 |
| 22–23 | resident.c/h | 常驻会让下一次普通启动复用旧状态。首期排除，未来必须显式区分恢复和新开 |
| 24–27 | diag_d、gated_60fps、I4、route_b_integ2 | 集成可运行与所有场景达标分开。对照竞争条件和呈现线程，逐帧关联长停顿 |
| 28–30 | scalpel1/2/3 三份报告 | 模拟预算、提交 CPU、GPU 分阶段核算。估算节省与端到端实测分栏 |
| 31–35 | T10_1、T10_T11、V6、Wave5 fastpaths 和 LLVM | 160 Hz 是研究目标。V6 仍有一门失败。LLVM 留用 610 项，另排除 11 项结果偏差和 4 项字节差异。借鉴逐项淘汰，无需统一重编译 |
| 36–40 | rb_async_sim.c/h、scalpel1_wiring、sim_kernels.c/h | 运输时钟、寻路预算、内核与线程边界耦合。逻辑降频和异步改变时序，退出默认透明组合 |
| 41–43 | rb_veh_interp.c/h 及 wiring | 车辆显示插值与真实模拟更新分开。固定映射不用于识别社区构建 |
| 44–46 | scalpel2_wiring、zc_d3d9 与 hooks 头文件 | 依赖现有渲染上下文与资源所有权。不能用启动参数凭空提供 |
| 47–51 | R06 objects、R07 terrain、R08 roads、R09 units、R10 core | 分项检查变换、地形网格、道路批次、单位 LOD、灯光与可见性。逐类回退 |
| 52–53 | rb_zc_d3d9_rcq.c/h | 命令队列、状态同步与向量化剔除均有实现前提，CPU 指令能力与平台分别判定 |
| 54–56 | dxvk_sub6ms.conf、rb_gpu_sub6ms.c/h | 图形层配置与内部着色器、AO、过滤优化分开。不得覆盖社区画质设置 |
| 57–62 | b3_com_lock_opt、b4_sim_decouple、b8_shadow_stagger 各 c/h | 上传锁、模拟唤醒、分帧阴影分属三种等待与画质权衡，不作为通用启动预设 |
| 63–66 | guest_shadow_skip、particle_vb_fast 各 c/h | 跳过阴影和粒子缓存需验证失效、视角变化与视觉差异。不能仅凭平均帧率启用 |
| 67–68 | pdr144_bug6_fix_excerpt、MANIFEST | 呈现线程让步针对特定锁竞争，节选不能充当独立修复。清单用于核对附件身份 |

社区资料补足原版侧的限制。sc13-stuck-load-fix 的时间问题须在对应入口复现。sc13-car-update-pseudocode 与 sc13-traffic-helper 提供重复计算候选和交通对照数据。它们均不足以证明其他构建实现相同接口，详见 [本机与社区对照](PERFORMANCE.md)。
