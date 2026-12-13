# 8K 帧耗时短测

在 x86 MSVC 开发环境的空白项目 tmp 子目录执行
`python -B PATH/stage.py RUNTIME_DIR RECIPE_H DXVK_X86_DLL`。
输入分别为现有 native_map_runtime 源目录、同版已验证的 recipe.h 和 DXVK x86 d3d9 库。
安装 Rust i686-pc-windows-msvc 目标。构建在临时副本中接入设备回调，原运行库源码不变。
probe.dll 使用测试宿主，仅用于离线验证。d3d9.dll 链接正式地图运行库，非游戏进程跳过地图初始化。
脚本只构建和测试，不部署。游戏仍由用户启动。

设备就绪后在已有运行库日志中查找 sdk-present-v2 ready。
`python -B PATH/report.py RUNTIME_LOG PID` 按顺序列出该进程的完整窗口。
每窗 120 个连续成功的 IDirect3DDevice9::Present 间隔，active 取自 authoredMapActive()。
切换提交线程、设备、地图激活状态变化、失败或超过 1 秒的中断会清空当前窗口。
写日志后的首个间隔跳过，因此窗口之间存在空隙。其他交换链路径不在此计数内。

outside_ms 是上次 Present 返回到本次调用开始的平均墙钟时间，包含模拟、绘制、调度和等待。
present_ms 是调用内部平均墙钟时间。两项都不能直接解释为 GPU 执行时间。
slow 为总间隔超过 50 ms 的次数，另两项独立统计各段超过 50 ms 的次数，不可相加。
固定视角与平移分别维持约 15 秒即可。保留 DXVK 和原地图包，单独核对游戏内显示和卡顿。

v2 将同一提交线程第一次成功的 BeginScene 入口作为分界。before_scene_ms 和 after_scene_ms
分别是上次 Present 结束到该入口、该入口到本次 Present 开始的平均时间。两段可能都包含等待，
不能将其中一段直接当作模拟时间。没有标记时不输出分段均值，scenes 表示有效间隔数。
thread_cpu_ms 根据 GetThreadTimes 的内核和用户时间增量计算，仅覆盖 Present 外部。
residual_ms 是相同样本的墙钟时间减去线程 CPU 时间，可能包含调度延迟、等待和计时误差。
CPU 记账粒度较粗，请结合 cpu_samples 和多个完整窗口判读，负残差保留原值。
report.py 仍可读取 v1 日志。比较快慢两段时保持视角和模拟速度一致。
