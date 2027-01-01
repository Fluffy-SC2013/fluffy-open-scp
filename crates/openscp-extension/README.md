# openscp-extension

开发源码通过 `ModelProvider`、`ModelRequest`、`ToolSpec` 和 `ToolCall` 提供单轮模型和工具契约。
参见 [JSON Schema](schema/llm-v1.schema.json) 与 [SDK 调用示例](../openscp-sdk/INTERFACES.md)。授权和执行由宿主负责。

OpenSCP 扩展机制的首个 SDK 增量：纯清单解析、能力兼容判断、语言文本解析、
JSON Schema 和无副作用 CLI 执行计划。无需安装 Simoder 或链接宿主应用。

```rust,no_run
use openscp_extension::{Context, Manifest, plan_exec};
let manifest = Manifest::parse(&std::fs::read("openscp.extension.json")?)?;
let context = Context {
    extension_dir: std::env::current_dir()?,
    project_dir: None,
    task_dir: std::env::current_dir()?.join("tmp/my-task"),
};
let plan = plan_exec(&manifest, "inspect", &context, &["core.command@1"])?;
// Host reviews the executable and obtains authorization before process execution.
# Ok::<(), Box<dyn std::error::Error>>(())
```

SDK 调用方启用 `openscp-sdk` 的 `extensions` feature，使用
`openscp_sdk::extensions::{Manifest, Context, plan_exec}`。Rust 依赖可选，
其他语言直接使用 `schema/manifest-v1.schema.json` 和 JSON 清单规范。
不改变原 SDK 默认 feature。该接口以 openscp-extension 0.1.0 发布。

兼容规则：未知可选元数据保留；未知必需 feature 只禁用相应范围；未知 CLI
执行字段禁用该命令；重复 JSON key 在任意层级拒绝；多入口命令拒绝。
MCP/RPC 清单可读取但执行适配器尚未实现，调用方自报支持也不会使其可执行。

本库不启动进程，不创建目录，不解析 PATH 或读取凭据，不修改项目或安装。
ExecPlan 提供 argv、cwd、TMP/TEMP、超时和可选结果路径。
宿主还需实现最终路径/重解析点检查、全新 task/temp 创建、可执行身份与授权、
子进程树监督、取消/超时、日志限额及结果/产物验证；计划不是可执行权限。
这些 CLI 执行职责现由独立可选 `openscp-extension-host` 提供，本清单库仍不含副作用。
应用贡献入口、MCP/RPC、自定义界面和运行期热重载尚未实现。

Schema 是作者检查工具；运行期解析器额外执行 SemVer、唯一 ID、路径和能力检查。
运行期允许未来入口保留为不可用命令，v1 作者 Schema 要求声明一种已知入口。
详见 [设计提案](../../docs/extensions/README.md)。

## Scoped callback delivery (SCP-72)

The editor or launcher owns a single entry for each admitted capability. Only dispatch events the host actually produces. Never install game probes or infer game events from worker activity. Use
`ModDispatcher::open` with the active region, authenticated requests, trusted
providers and the same session deadline as the cooperating runtime. Check
the plan and the optional dispatcher. Register only after launch negotiation
confirms the selected provider, interface major and revision. Never accept an
owner name directly from a callback.

At a safe point on the owning thread, call `dispatch(scope, id, &input,
|id| runtime.active(id))`. Observers see the original value in stable owner
order. Transforms run by ascending order then owner. An exclusive operation
requires a single admitted owner. Apply a replacement only after the entire
call succeeds. A failed transform discards partial output. Check `faults` for
the failed owner and cause. Observers continue independently. An unwind
cannot undo side effects or recover an abort or a native crash.

Unload at safe points. Reentrant attempts return `Reentrant`. Use
`switch_scope` to retire the old dispatcher before activating a new region.
Re-register callbacks explicitly after checking the new plan. If admission
fails, neither scope remains active. On host loss, call `disconnect` on both
runtime and dispatcher, including idle dispatchers. Poll `is_active` on idle
ticks to release expired callbacks. Remove host entries before unloading
the underlying modules. Use weak references for callbacks that refer back
to the dispatcher.
