# SimCity64 Portable v5.6.1 与 32 位进城路径的对应关系

2026-12-21 离线检查。提供者报告秒级进城。交付目录没有 logs，Games 下没有文件，无法确定城市规模、冷热缓存、首帧与可操作时间。未启动游戏，未执行随包脚本。以下字段来自 PE 的 .rdata 中的报表模板，不能当成运行计数。

## 两套启动配置的共同部分

Play_SimCity64_Compat.cmd 和 Play_SimCity64_RTX.cmd 均在变量未定义时设置 SC2013_T10_L02=1 和 SC2013_T10_L02B=1。两者的 SC2013_VK_PRESENT 默认值分别为 0 和 1。可以把加载优化和 Vulkan 呈现分开研究。总开关不能证明所有子项都已启用。

按 [32 位既有记录](../save-loading-optimization-and-sub-5s-architecture-2026-12-12.md) 的阶段对照。次数来自历史样本，不代表本次 64 位样本。

| 32 位历史热点 | SimCity64.exe 的 sc2013.t10.* 字段 | 32 位独立验证建议 |
|---|---|---|
| 前置解析，约 161 万次小读 | l02.prof 的 rl_fs_hits、r32_fs_hits、r32_buf_hits | 回放同一读序列，比较有界预读前后的底层读取次数、短读、定位和 EOF |
| ui78=7，约 270 万次 inflate | l02b.o3_zstream 的 chunk_bytes、reads_4b、r32_direct_fast、buf_hits、host_inflate_calls | 优先用固定大小缓冲分块解压，保留每次 4 字节读取语义。比较输出、流位置、截断错误和峰值内存。est_guest_inflate_calls 是估算值 |
| ui78=7，约 2688 万次裁剪 | l02b.o1_clip 的 total_fast、total_mismatches、alias_hits、guest_mxcsr_nondefault | 保留浮点舍入和输入输出重叠语义，逐顶点核对退化边界 |
| 道路与路口重新生成 | l02b.p1_geom_cache 的 save_sha256、box_idx、load_sim_tick、save_hash_ms、hits_path、hits_isec、mis_verts、mis_idx、mis_mgrp | 分开计算存档哈希成本与网格复用收益。换城、路网变化、损坏缓存均须回退重建，限制驻留字节数 |
| ui78=6，主线程完成队列与四槽纹理环 | l02.prof 的 pump_boosted、g3_g3b_last_unready 和 l02b.o6_texring 的 configured_slots、published_extra、dup_inflight_skipped、alloc_fail | 分开评估完成队列预算与并发槽位，记录未就绪资源和地址空间峰值，保留就绪判定 |

README_FOR_AGENT.md 提到首次生成 l02b_geom_cache 和 Vulkan 管线缓存。首次、同档重载、修改路网后重载应分列，另记是否有 SLDelta。没有证据可把热加载收益全部归给位宽或某一个开关。

## 光照线索

两套脚本都有 SC2013_T10_2_SHADOW_CADENCE=6,8,12 和 SC2013_T10_1_SHADOW_STAGGER=1。可独立研究阴影更新错帧，检查镜头移动和昼夜过渡。SC2013_RB_LIGHT_HZ=16 与交通、行人参数并列，无法据此推断场景光照刷新率。

sc2013_vk_world.dll 包含 VK_KHR_ray_query、rt_shadow_svgf_dispatches、fetch_shadow_hist、store_shadow_hist、sun_color_twilight 和 city_lights_f。它们支持进一步研究光追阴影、历史滤波和暮光着色，无法确认实际使用的着色路径或建筑窗灯生命周期变化。

## 样本指纹

bin 下三个文件的 PE Machine 均为 0x8664。主程序还导入 unicorn.dll，仅凭宿主架构无法判断所有逻辑是否已原生化。

| 文件 | SHA-256 |
|---|---|
| SimCity64.exe | 8d38d457c22053a215a3ab37dafacbfc1aa17e83bc78484b252a8de326b8ed4c |
| glassbox64.dll | 5059bda35ee87f5c1b4e0c6e299a789c8eccfc2b22508195df4508a18b370c5c |
| sc2013_vk_world.dll | 6546bd5bb72ae80292128352bcc7b6e44b6df16cec992af4c6e753e345204ee5 |
