# SCP-76 · Windows x86 合作宿主验证端

独立消费端仅启用本地 openscp-sdk 的 launch、extensions。现有应用和 SDK 默认功能不变。
stage.py 从 65855023 提取 R11 至构建目录，仅在既有目录发现、地形初始化与结束处通知观察者。
游戏线程只在地形切换时发布原子状态，后台线程每秒采样一次。快速切换可能合并为一条。
读缓存针对观察者的地图归属查询，不改变游戏的原查询。两位订阅者是内置测试回调，
第三次采样卸载一位，下一代重新注册。pilot.fallback 在第三次采样主动失败一次，
仅用于验证回退。不能由此推断游戏帧率、第三方 Mod 或其它游戏版本的兼容性。

## 本地构建

使用 x86 MSVC、Rust i686-pc-windows-msvc 和已缓存依赖。
将 TMP 和 TEMP 都设为仓库 tmp/sdk-kanban-20261219 的绝对路径，预置相邻
compat-20261213/recipe.h，执行 python -B stage.py。脚本校验配方并构建、运行代理
烟测及独立进程自检，不部署或启动游戏。制品位于 TMP/live 下的
r11/probes/runtime/native_map_runtime/d3d9.dll 和
target/i686-pc-windows-msvc/release/openscp-host-pilot.exe。
后者绑定本次 DLL 哈希、游戏版本与隔离路径。仅用于该机测试。

## 用户验收

在 TMP/live/OpenSCP-Verify 下使用独立 SimCity、SimCityData 和无存档的
SimCityUserData。验证版 DLL 位于 SimCity，启动器为同级目录外的 OpenSCP-Verify.exe。
先关闭游戏。--preflight、--ordinary-preflight 不启动游戏，--self-test 仅启动测试子进程。
双击启动器使用增强模式。Ordinary.cmd 调用 --ordinary，使用同一隔离 DLL，关闭回执。
不要同时启动两个游戏，不要从 Dawn 启动本次测试。

1. 冷启动到主菜单，若卡住或缺少 Verified 回执，退出，不进城、不保存。
2. 菜单停留 5 秒，观察 maps=3、hits 增长、observers 从 2 到 1、canary=1。
3. 在自制 8K 地图新建一次性城市，停留 5 秒，观察 listed=true 和 invalidations 增长。
   返回主菜单再等待 5 秒，检查地形释放时环境归零，然后正常退出。不要加载正式存档。
4. receipts 下每次生成一份 JSONL，末行记录退出状态。fixtures 单独存放模拟结果。
   会话最长 4 小时。断开不重启游戏。正式使用仍走原启动入口。

## 发布边界

本地源码消费不等于注册表已发布。相对 sdk-v0.3.12，发布前需复核 dbpf、rw4、
sc-properties、scmod、sc-launch、openscp-extension 与 openscp-sdk 的版本和精确依赖，
按依赖顺序发布并让消费端显式选择协商和回执路径。保留普通启动作为默认。
此验证端不发布，游戏文件与本地配方不随 SDK 分发。
