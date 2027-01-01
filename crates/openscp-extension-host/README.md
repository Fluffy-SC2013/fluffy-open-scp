# openscp-extension-host

开发源码另提供进程内 `ToolRegistry`、`ToolContext` 和 `ToolExecutor`，使用相互独立的工具授权。
参见 [SDK 接口索引](../openscp-sdk/INTERFACES.md)。注册本地工具不会执行 CLI 或连接模型。

可选的原生 CLI 执行宿主，独立于 Tauri、SQLite、游戏和网络。该接口以 openscp-extension-host 0.1.0 发布。
纯清单调用方仍只需 `openscp-extension`；Rust SDK 宿主启用 `extension-host` feature。
社区工具继续提交同一份 JSON 清单，无需链接这个库或实现服务。

```rust,no_run
use openscp_extension::Context;
use openscp_extension_host::{Host, Outcome};
use std::sync::atomic::AtomicBool;
let host = Host::default(); // clones share a four-invocation budget
let context = Context {
    extension_dir: std::env::current_dir()?,
    project_dir: None,
    task_dir: std::env::current_dir()?.join("tmp/new-task"),
};
let prepared = host.prepare(&std::fs::read("openscp.extension.json")?, "inspect", &context)?;
// Display prepared.review(), including canonical executable, hash and exact argv.
// This boolean comes from the host, never from plugin metadata.
let approved_by_host = false;
let report = host.execute(prepared, |_| approved_by_host, &AtomicBool::new(false));
assert_eq!(report.outcome, Outcome::Denied);
# Ok::<(), Box<dyn std::error::Error>>(())
```

SDK 门面为 `openscp_sdk::extension_host::{Host, Options, Outcome}`；
Context 和清单规范继续从 `openscp_sdk::extensions` 获取。

## 已实现

- `prepare` 解析原始清单字节，仅支持真实存在的 CLI 能力；不创建任务目录。
- 显式解析 PATH 中的绝对目录；可执行文件路径和完整 SHA-256 进入只读 Review。
  Windows 只启动原生 `.exe`；脚本通过明确指定的解释器和 argv 运行，不自动走 shell。
- `execute` 消费一次 Prepared，在宿主授权后重查目录、程序内容和任务目录新鲜性。
  拒绝已有任务目录，不覆盖历史产物；拒绝执行路径中的符号链接/Windows reparse point。
- 按 argv 执行，无 stdin；TMP/TEMP/TMPDIR 固定为任务内 temp。Windows 不显示控制台窗口。
  先清除继承的 OPENSCP_RESULT_FILE，仅为声明了 resultFile 的命令注入本任务结果路径。
- Windows 使用 Job Object，在挂入 Job 前暂停子进程；Unix 使用新进程组。
  超时/取消只终止自有任务树，普通父进程退出后也清理子进程；CLI 不是后台服务入口。
- stdout/stderr 并发排空，默认各保留最近 2 MiB，总共 4 MiB，标记截断及原始字节数。
- 区分取消前未启动与启动后副作用未知；不会自动重试。清理失败报告 unknownOutcome，
  原取消/超时原因保留。管道 EOF/进程退出清理期限为 3 秒，失败不会声称成功。
- 普通 CLI 的退出码即执行结果；声明 resultFile 时额外校验 1 MiB JSON、重复键、诊断类型、
  任务内普通文件及 SHA-256。每文件默认 1 GiB、全部产物 4 GiB，由宿主 Options 设置。
- 任一产物验证失败则不返回部分清单；保留已解析的诊断、退出码、原始日志和失败阶段。
  缺失或损坏的 resultFile 保留在任务目录供检查。零退出码不代表 package 或游戏运行验收。
- Report 包含插件 ID/版本、程序路径/哈希、退出码、阶段、原诊断、日志及验证后的产物。
  宿主可将记录接入 Actions；本库不连接应用数据库，也不自动部署任何文件。

## 边界

这是用户权限下的进程监督，不是安全沙箱。解释器参数、脚本、依赖 DLL 与可执行文件哈希
不是同一种身份；宿主授权必须考虑完整 Review，不能仅凭程序哈希放行新参数。
Windows 保持只读共享文件句柄阻止被审阅程序的写入/替换；Unix 在启动前重验哈希。
这些检查不承诺抵御同一用户的恶意并发路径替换，仍存在 OS 级检查/使用竞态。
产物哈希代表检查时内容；后续使用方须重验，不能把返回路径当永久授权或不可变内容。

任务目录的父目录需由调用方提前创建。失败/拒绝不删除历史目录，便于保留证据。
宿主不重写 OS 的临时目录全局配置；仅给自己的子进程传递 TMP/TEMP。
Unix 子进程若自行逃离进程组，不在清理保证内；不承诺宿主被强制杀死后的回收。
正常返回、取消和超时均执行受监督树的清理；未知清理结果须由应用如实显示。

MCP/RPC、自定义 UI、扩展市场和应用贡献入口尚未实现；不会将声明误报成可执行能力。

## 验证

`cargo test -p openscp-extension-host --features test-fixtures` 使用可选 Rust 原生夹具，
不需要 Python/Node/Simoder/游戏。测试进程的 TMP/TEMP 须提前设置到项目 tmp 下。
覆盖授权拒绝、成功/失败、中文路径和 argv、日志洪泛、结果错误和额度、Windows junction/
Unix symlink 产物、目录冲突、程序身份、超时/取消、无关进程不受影响及父进程退出后清理。
`test-fixtures` 只供验证，不应由生产消费者启用。

进程树后端锁定 process-wrap 10.0.1，核对其 std JobObject/ProcessGroup 实现后接入，
不复制或自行维护 Win32 unsafe 进程控制代码：
[JobObject 源码](https://docs.rs/crate/process-wrap/10.0.1/source/src/std/job_object.rs)、
[ProcessGroup 源码](https://docs.rs/crate/process-wrap/10.0.1/source/src/std/process_group.rs)。
