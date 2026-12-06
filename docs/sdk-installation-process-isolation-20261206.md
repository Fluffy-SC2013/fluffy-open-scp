# SDK 安装实例进程隔离 — 2026-12-06

发布更新：sc-launch 0.1.3、sc-protocol 0.1.1、openscp-sdk 0.3.1 已于2026-12-06
发布到crates.io。纯registry消费者x64/i686各7项及Dawn正式依赖23项测试通过，下载包
校验和与发布源码已核对，见[发布回执](releases/native-sdk-0.3.1.json)。Dawn锁文件已恢复
正式registry依赖；当前运行包尚未替换。下文“尚未发布”等为实现阶段的历史状态。

用户场景：正版运行时，不能因此禁止另一个安装目录卸载Mod。

根因有两层：Dawn写入入口使用全局tasklist/SimCity前缀检测；已发布SDK的CIM读取
当前EA进程时ExecutablePath为空，返回Unknown。Windows的
PROCESS_QUERY_LIMITED_INFORMATION + QueryFullProcessImageNameW能读取同一进程路径。

统一实现位于sc-launch，通过openscp_sdk::launch公开。sc-launch 0.1.3、SDK 0.3.1
是本次源码版本，尚未发布。工作区补回已发布0.1.2的process/PlayTimeTracker契约，
保留其路径分类、PID+创建时间及计时语义，并将原生枚举改为只读Windows API。
FFI仅允许在独立process_native模块内；其他sc-launch源码继续deny unsafe。

```rust
use openscp_sdk::launch::process::ProcessScanner;
fn before_content_write(root: &std::path::Path) -> Result<(), openscp_sdk::launch::Error> {
    ProcessScanner::for_installation(root)?.ensure_stopped()
}
```

- for_installation：匹配规范化安装目录的后代进程路径，路径分隔符边界防止同前缀目录误匹配，
  同时保护SimCity前缀的改名地图运行程序及恢复程序。
- for_executable：匹配显式选中的exe，包含改名地图运行程序；new保留原SimCity.exe契约。
- Running返回launch.game_running；Unknown返回launch.process_identity_unknown；
  枚举错误及超时保留Error，不能当作NotRunning。
- 未知同名进程无法安全确定所属安装时仍保守拒绝写入；本机EA进程已经由原生查询消除该未知。
- SDK不操作游戏，不处理启动器的安装配置、授权或Mod卸载业务。

Dawn删除自有扫描/路径分类及tasklist实现，所有7个写入闸门通过SDK按选中实例判断，
包括SCMOD两阶段安装、原生package安装、Mod卸载、.scp同步、播放集保存和删除。
Dawn已有未提交的卸载/UI改动保留，未覆盖或混入SDK提交。

本机只读验证：PID34704仍运行，D:/real-ea/SimCity为Running，返回game_running；
D:/ea-games/simcity_offline/SimCity：Cites of Tomorrow为NotRunning，写入检查通过。
精确exe扫描从旧版Unknown变为Running，未解析PID清单为空。未实际删除任何Mod或操作游戏。
日志：tmp/instance-process-20261206/live-sdk-check.log。

检查：sc-launch原生身份读取、不同目录/同前缀目录/改名程序、未知身份、PID复用、
计时边界、启动计划和SDK测试通过，相关严格Clippy通过；Dawn SDK/App/Platform共23条
测试通过，覆盖正常安装与卸载入口。Dawn验证使用命令行本地SDK patch，不绑定绝对开发路径到源码。
其Cargo.lock已解析到开发SDK；正式消费前需发布新版并重新生成注册表依赖锁文件。
未发布SDK、未构建替换Dawn运行包，当前已打开的Dawn不会自动更新。

只读复核示例（需按项目约定先设置TMP和TEMP）：

```powershell
cargo run -p sc-launch --example scan_installations -- D:/real-ea/SimCity 'D:/ea-games/simcity_offline/SimCity：Cites of Tomorrow'
```
