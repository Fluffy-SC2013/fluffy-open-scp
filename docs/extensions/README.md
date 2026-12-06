# OpenSCP 扩展机制设计草案 v0.1

日期：2026-12-06。状态：设计提案；清单/兼容判断/CLI 执行计划已有未发布 SDK 实现，
CLI 执行宿主已有独立可选实现，界面贡献点和 MCP/RPC 适配器尚未实现，示例不是当前 OpenSCP 可加载的插件。
实现入口：[openscp-extension](../../crates/openscp-extension/README.md)。

## 目标与边界

社区作者可以只写一份 JSON 清单，把已有工具接入 OpenSCP；不要求链接 Rust SDK、
改写工程格式、安装额外运行时或实现常驻服务。高级能力逐步增加，基础接入保持可用。
OpenSCP 维护公共入口和合同，社区工具维护自己的业务能力。

现有 `openscp-sdk` 继续提供格式、安装、存档和启动库。拟新增独立的
`openscp-extension` 合同包，再由 SDK 的可选 `extensions` feature 导出；
不改变默认 feature，不复用面向游戏载荷的 `sc-protocol`。
规范和 JSON Schema 应可单独使用；Rust、TypeScript、Python 辅助库均为可选项。

依赖方向：OpenSCP 界面 → 扩展宿主 → 公共合同 ← CLI / MCP / RPC 适配器。
合同不依赖 Tauri、SQLite、Simoder 或游戏进程。协议版本不绑定 OpenSCP 产品版本。
本设计不改数据库启动、游戏渲染、构建配方或部署实现。

## 三种接入方式

| 方式 | 作者新增内容 | 宿主承担 |
| --- | --- | --- |
| `exec`，首选 | 清单中声明现有程序及参数 | 上下文替换、启动、stdout/stderr、退出结果 |
| `mcp`，复用已有服务 | 清单映射已有工具名和参数 | MCP 客户端、能力发现、结果转换 |
| `rpc`，有交互需求时 | `initialize`、`execute` 两个方法 | 协议握手、调用、可选事件与任务 |

静态清单本身无需初始化方法。首版入口为命令和命令参数表单；
日志与产物由任务结果显示。不引入任意网页、DOM 注入或自定义编辑器。
网址、文件打开等贡献点留待后续以可选 feature 增加。

## 最小清单

文件名 `openscp.extension.json`，由用户显式导入文件或目录；不自动执行工作区内发现的清单。
见 [CLI 示例](examples/cli/openscp.extension.json)。示例工具为虚构名称，不包含可执行文件。

必需字段只有 `manifestVersion`、`id`、`name`、`version`、`commands`。
最小命令只有 `id`、`title` 和一个执行入口：`exec`、`mcp` 或 `rpc`。
至少一条命令；清单内命令 ID 唯一，对外名称为 `<extension-id>/<command-id>`。

| 字段 | v1 语义 |
| --- | --- |
| `manifestVersion` | 整数主版本，首版为 `1` |
| `id` | 小写点分命名空间，例如 `org.example.converter`，段内可含数字和连字符；安装后不变 |
| `name`、`title`、`description` | 允许字符串或语言映射；推荐同时提供 `zh-CN`、`en-US` |
| `version` | 插件自身 SemVer；不承担协议兼容判断 |
| `requires` | 可选的必需 feature 列表，缺省 `[]` |
| `commands` | 命令列表，使用声明式标签及执行入口 |
| `adapters` | 可选的 MCP/RPC 连接定义；CLI 不需要 |
| `extensions` | 可选的第三方命名空间数据，不自动执行或授予权限 |

命令 ID 为 `[a-z][a-z0-9._-]{0,63}`；语言匹配顺序为精确 locale、语言前缀、
`en-US`、按 locale 键字典序的首个映射值。空语言映射无效。宿主内建文案维持中英文 i18n。
所有新增可选字段都必须规定缺省行为。

### CLI 默认行为

`exec.program` 必需；`args` 缺省 `[]`；`cwd` 缺省任务目录；
`timeoutSeconds` 缺省 `300`，允许 `1..86400`。程序相对路径以扩展目录解析，
裸程序名按用户环境 PATH 查找。解析后的程序路径在执行前可查看。
不下载二进制，不运行安装脚本，不提供自动 shell 模式。

参数始终按 argv 数组传递。占位符只允许整项使用，不支持字符串内插、表达式或命令替换：

| 占位符 | 来源与含义 |
| --- | --- |
| `${projectDir}` | 用户当前选择的项目根目录；无项目时该命令不可用 |
| `${extensionDir}` | 已导入扩展目录 |
| `${taskDir}` | 宿主创建的本次任务目录 |

程序路径不允许占位符；`cwd` 只接受上述三个占位符之一。
普通参数保留字面值，出现未知 `${…}` 则禁用该命令并显示原因。
首版不自动提供游戏路径、凭据、任意文件读取或项目数据库连接。
`TMP`、`TEMP`、`TMPDIR` 指向任务目录下的 `temp/`；本仓库开发任务一律位于
`D:/rust/packages/fluffy-open-scp/tmp/extensions-YYYYMMDD/` 下，不使用系统临时目录。

普通工具零改造：stdout/stderr 作为有界日志，退出码 0 表示进程成功，其余为失败。
不从日志关键字猜成功、产物、游戏运行效果。不强制工具输出 JSON。
每任务默认保留最近 4 MiB 日志，截断显式标记；活动进程数默认上限 4。
这些为宿主资源策略，不作为社区工具的业务预算。

### 可选结构化结果

命令可设置 `resultFile: "result.json"`，并在其 `requires` 中添加
`core.result-file@1`。宿主提供 `OPENSCP_RESULT_FILE` 绝对路径，工具写入 JSON；
工具不采用此约定时可由维护者编写薄包装脚本，不能要求所有工具修改输出格式。
该 feature 的初始集合包含 `core.command@1`；feature 字符串中的版本是能力主版本。

`resultFile` 必须是任务目录下的相对路径，禁止绝对路径、`..`、重解析点逃逸；
宿主读取前检查最终路径且限制文件为 1 MiB。

```json
{
  "summary": "Build completed",
  "artifacts": [{ "path": "output/mod.package", "kind": "package" }],
  "diagnostics": [{ "severity": "warning", "message": "Example warning" }]
}
```

`summary`、`artifacts`、`diagnostics` 都可省略；kind 是展示分类，不决定安装路由。
产物路径相对任务目录解析，需存在且通过同样的路径检查；不允许借结果指向任意本机文件。
非零退出码始终失败，即使结果文件存在；声明结果文件而文件缺失或无效也失败。
原退出码、stderr 和失败阶段必须保留。产物不会自动部署，安装仍走既有 SDK 验证入口。

## MCP 适配器：复用原服务

见 [MCP 示例](examples/mcp/openscp.extension.json)。`adapters.<id>` 定义
`type: "mcp"` 与 `connection`，命令用 `mcp.adapter`、`mcp.tool`、`mcp.arguments`
映射已有工具。首版接入宿主中由用户配置的连接引用，不把 token 写入扩展清单。
连接详情、服务启动、MCP 版本协商由通用适配器处理。

宿主通过正常 MCP 初始化和 tools/list 获取工具；仅暴露清单明确列出的工具，
不自动把服务全部能力注册成 OpenSCP 命令。工具不存在时只禁用受影响命令。
arguments 首版只允许 JSON 字面量；动态参数表单后续独立增加。
tools/list 只证明入口存在，不证明权限获批或游戏功能可用，调用前仍检查服务运行状态。

MCP `isError` 映射任务失败，传输异常保留原始诊断；文本结果可直接展示，
结构化内容由命令映射器处理。外部返回的链接和文件路径不自动导入或执行。
通用 MCP 工具存在，也不等于通过 OpenSCP 定义的标准能力一致性检查。

## RPC 适配器：只要求两个方法

传输首版仅支持 stdio：UTF-8、一行一条 JSON-RPC 2.0 消息；stdout 仅承载协议，
stderr 为日志。单行不超过 1 MiB。适配器 `type: "rpc"`，启动信息沿用 exec 的
`program` / `args`；命令声明 `rpc: { "adapter": "main", "operation": "inspect" }`。
宿主只在第一次需要时启动，每个适配器独立子进程，空闲可退出，无需常驻系统服务。

1. `initialize`：输入支持的 `protocolMajors: [1]`；返回选定的 `protocolMajor: 1`
   和 `operations: ["inspect"]`。10 秒握手超时；无共同版本则该适配器不可用。
2. `execute`：输入 `operation`、`taskId`、`context: { projectDir?, taskDir }`、
   `arguments`；返回与结构化结果一致的对象。同步实现即可，无需事件系统。

本版 RPC 命令的 arguments 也是 JSON 字面量，缺省 `{}`。命令超时沿用 CLI 规则。
JSON-RPC id 只负责关联响应，taskId 用于记录任务和诊断；未知方法返回 -32601，
非法参数返回 -32602，业务错误使用 -32000 并携带稳定 `data.code`。
原错误来源、阶段及消息保留，不将异常响应变成成功空结果。

`initialize` 可以额外返回 `features`，例如 `core.progress@1`、`core.cancel@1`。
progress 使用 `task/progress` 通知 `{ taskId, message, fraction? }`，fraction 为 0..1；
cancel 使用 `cancel({ taskId })` 请求，确认收到不等于操作已回滚。
这些功能未声明时宿主不调用。工具只实现基础两个方法仍完整兼容。

不自动重试任何 execute。运行中断、超时或进程退出，若无法证明未产生副作用，
结果记录为 `unknownOutcome`，而非宣称回滚；用户可检查后主动重试。
取消先请求可选 cancel，否则停止自有子进程树；MCP 适配器不得终止共享服务或游戏。
进程隔离只隔离崩溃，不等于文件系统沙箱；原生工具仍以当前用户权限运行。

## 开放扩容与兼容规则

清单主版本、RPC 主版本、feature 主版本、插件自身版本分别管理。
v1 主版本内只添加有默认行为的可选内容，不改变已有字段的含义。

| 情况 | 宿主行为 |
| --- | --- |
| 未知可选描述字段 / 命名空间数据 | 保留，不执行；允许加载 |
| 未知执行入口或该入口安全相关字段 | 禁用对应命令，显示原因 |
| 未知清单级 `requires` | 整个扩展不可用 |
| 未知命令级 `requires` | 只禁用对应命令，其余继续工作 |
| 新能力只用于部分命令 | 放在命令 requires，不提升为全扩展要求 |
| 未知 adapter 类型 | 只禁用引用它的命令 |
| 不支持的清单主版本 | 不加载，保留原文件并给出兼容诊断 |

已知字段的类型错误、重复 JSON key、重复命令 ID、多执行入口一律拒绝；
解析清单不执行代码。`exec` / `mcp` / `rpc` 及其连接配置为安全相关封闭字段集合，
新增安全语义必须附带必需 feature 或新主版本，旧宿主不得猜测。
最小 CLI 命令隐含 `core.command@1`，其余 requires 缺省空；重复 feature 合并。
未知操作参数由提供方按该操作的 schema 验证，不由宿主凭空推断。

命名空间以 `core.*` 表示公共能力，社区用自己扩展 ID 前缀试验；
公共能力标准化后保留旧名过渡适配器。第三方能力不需要进入官方注册表才能使用。
manifest 的 ID 只是名称，不证明发布者身份；同 ID 的另一来源不能静默覆盖已安装扩展。
兼容升级按显式替换进行；运行任务继续绑定原清单和程序版本，新版本用于后续任务。

第一版不要求签名、公有市场、中心账号、自动更新或在线注册。
用户可直接导入本地目录；宿主在首次执行及程序内容变化后提供清晰的执行授权，
授权不由插件自报字段决定。声明清单可解释操作范围，但不能约束任意原生程序行为。

## Simoder 接入与首版范围

源码快照：Simoder `faef86e`、Base `9a1d9e0`、MCP `0919507`。
Base/MCP 最近一次 fetch 连接重置，以上仅描述本地已核对版本。

| 候选集成 | 接入路径 | 验收边界 |
| --- | --- | --- |
| 状态和日志 | 清单映射 MCP 的 runtime_state / logs 工具 | 核对实际 capability 和服务返回，不保证快照原子性 |
| 现有脚本构建 | 已有 CLI + 声明，必要时薄包装 | 必须先核对实际工具入口；本提案不虚构 Simoder 编译命令 |
| 热重载 | 后续适配器按真实可调用接口声明 | 不假定当前 MCP 已公开完整热重载操作 |
| 游戏内 UI / 脚本 VM | 保留在 Simoder / Base | 不将其移植为 OpenSCP 插件宿主 |

MCP 示例只映射已在本地 catalog 确认的无参 `simoder_get_runtime_state`。
它不自动获得更改 Mod、游戏输入、内存读写或启动游戏能力。
注意该只读工具目前与启停工具共用服务端 `ModsControl` grant；只读命令映射
不代表服务端已提供独立只读授权。工具缺少 grant 时显示原授权拒绝，不自动扩权。
当前 MCP 文档说明其本地引导会话自动获得内建 grants，尚缺完整逐客户端授权撤销；
因此 OpenSCP 的命令映射不能当作服务端权限隔离，适配时须如实展示服务边界。
JS/TS 当前不支持 PROP 命令和延迟游戏动作；TS 编译不含类型检查。
语义宿主表可选 v4 扩展与根 native ABI v2 分开处理，不能按营销版本判定功能。

## 实施顺序与验收

第一阶段只交付清单 Schema、纯解析器、exec 适配器、命令/日志/产物入口及复制即用模板。
第二阶段添加通用 MCP 适配器，验证 Simoder 真实只读工作流。
第三阶段有实际交互消费者时实现 RPC，不提前要求所有社区工具支持。
自定义 UI、编辑器 provider、复杂依赖求解、市场和远程宿主不进入首版。

拟议模块：`openscp-extension` 维护纯清单/兼容合同；独立 host 模块执行与授权；
Tauri 只做界面桥接。现有 SDK 的分发安装、进程保护及编译校验仍由原模块负责。
宿主状态存储位置与方式在实施时另行设计，不改冻结的 SQLite 启动链。

实施验收至少包含：零改造 CLI 正常/非零退出、含空格中文路径、项目缺失、
未知可选字段、未知必需 feature、旧宿主仅禁用新命令、日志截断、无效产物路径、
超时/取消未知结果、适配器崩溃、扩展更新时运行任务不变。
MCP 另外覆盖服务缺失、工具缺失、授权拒绝及 isError；RPC 覆盖握手不兼容、
重复/迟到响应和进程退出。无游戏依赖的 CLI 必须能在未安装 Simoder 时运行。
至少让一个普通 CLI 和 Simoder 适配器消费同一合同，才认定协议已完成首轮验证。

当前 SDK 增量已覆盖纯清单解析、能力兼容判断、JSON Schema、CLI argv/环境执行计划及独立消费者；
独立 CLI 宿主现已实现授权、进程树监督、日志及结果/产物验证，并以原生工具和 SDK 独立消费者验证。
应用里的命令/日志/产物贡献入口仍待接线；不能把 SDK 闭环视为桌面 UI 接入已完成。
普通 CLI 已执行真实原生夹具；Simoder 目前仅验证声明可解析和不可用原因可解释，未调用其 MCP 或进行游戏验收。

## 依据

- [现有 SDK 边界](../../crates/openscp-sdk/src/lib.rs)、[Simoder 调用合同](../native-sdk-simoder-workload.md)。
- [VS Code contribution points](https://code.visualstudio.com/api/references/contribution-points)：借鉴声明式贡献点。
- [VS Code Extension Host](https://code.visualstudio.com/api/advanced-topics/extension-host)：借鉴执行隔离。
- [JSON-RPC 2.0](https://www.jsonrpc.org/specification)：复用请求、响应与错误结构；任务和能力是本提案的附加合同。
