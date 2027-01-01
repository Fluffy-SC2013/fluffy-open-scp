# OpenSCP SDK 接口索引

第三方 Rust 代码直接依赖 `openscp-sdk`，使用下表的模块与原生类型。模型通过宿主授权的工具调用同一实现。v1 的 `llm` feature 只在当前开发源码中提供，构建时请指向这一版源码。已有默认 feature 和原生路径保持不变。

## 选择调用入口

每行覆盖该顶层模块的全部子接口。LLM 列只列出 SDK 实际提供的工具，未列出的函数全部保留给代码调用。表中工具均为第 1 主版本、只读、默认未授权。根类型 `Error`、`Result`、`ResourceId` 由 Rust 调用方使用。

| 模块 | 第三方代码使用的 Cargo feature | 原生用途 | LLM 工具或宿主职责 |
|---|---|---|---|
| `format` | 始终可用 | 文件签名识别 | `openscp.format.probe` |
| `package` | package | DBPF 包读写 | 仅代码，可由宿主持有已打开的包 |
| `resource` | package | TGI 校验、资源与可选材质配置 | `openscp.resource.identity` |
| `properties` | properties | 属性、地图状态和编解码 | 仅代码 |
| `rw4` | rw4 | 模型和材质 | 仅代码 |
| `argscript` | argscript | 脚本解析 | 仅代码 |
| `map` | map，原生地区读取另加 properties | 交通路径与离线地图 | `openscp.map.validate-routes`，显式绑定后可用 `openscp.map.list-regions` |
| `building` | package + properties | 建筑身份及父链 | 仅代码 |
| `save` | save | 存档读取与交换 | 仅代码 |
| `save_editor` | save-editor | 有限存档修改 | 仅代码 |
| `save_context` | save-context | 安装、身份、地区绑定 | 仅代码 |
| `protocol` | protocol | 消息编解码 | 仅代码 |
| `replay` | protocol | 离线消息回放 | 仅代码 |
| `distribution` | distribution | SCMOD、安装和回执 | 仅代码 |
| `visual` | visual | 场景数据 | 仅代码 |
| `restoration` | restoration | 城市还原 | 仅代码 |
| `hdpack` | hdpack | 高清纹理包 | 仅代码 |
| `save_visualization` | save-visualization | 存档可视化 | 仅代码 |
| `native_render` | native-render | GPU 绘制 | 仅代码 |
| `display` | 始终可用 | 显示与帧统计 | 仅代码 |
| `launch` | launch | 启动计划、进程启动 | 仅代码 |
| `extensions` | extensions | 扩展清单、能力匹配 | 模型与工具契约、Schema 校验 |
| `extension_host` | extension-host，内置工具另加 llm | 原生 CLI、授权执行 | 宿主注册、发现及执行工具 |

### 第三方代码直接调用

```rust
use openscp_sdk::format::{Format, probe};
assert_eq!(probe(b"DBPF").unwrap(), Format::Dbpf);
```

### 通过模型工具调用同一能力

```toml
[dependencies]
openscp-sdk = { path = "../openscp-sdk", default-features = false, features = ["llm"] }
```

```rust
use openscp_sdk::{extension_host::sdk_tools, extensions::ToolEffect};
use std::time::{Duration, Instant};

let tools = sdk_tools().unwrap();
let mut session = tools.context("example", None, Instant::now() + Duration::from_secs(30));
session.grant("openscp.format.probe", 1, ToolEffect::Read).unwrap();
let spec = session.list().next().unwrap();
let descriptor = spec.descriptor("zh-CN");
assert_eq!(descriptor["name"], "openscp_format_probe_v1");

// 模型返回工具名和参数。宿主提供调用 ID、授权范围与修订号。
let call = session.bind("openscp_format_probe_v1", "c1", br#"{"prefix":[68,66,80,70]}"#).unwrap();
let result = session.execute(&call);
assert_eq!(result.outcome.unwrap().data["format"], "Dbpf");
```

`sdk_tools()` 只构造本地注册表。启用 `llm,map,properties` 后，宿主可以使用 `register_region_reader`，按当前范围和修订号返回预先打开的 `Arc<Package>`。地区工具接受空对象，模型不能指定文件路径。交通工具检查原生编码和回读，结果不表示已经通过游戏验证。

## 注册自己的工具

业务工具通过相同的 `register` 入口声明和绑定。以下示例只返回草稿中的种子，用来展示宿主如何添加工具。

```rust
use openscp_sdk::{extension_host::{ToolRegistry, ToolContext}, extensions::*};
use serde_json::json;

let spec = ToolSpec::parse(r#"{
    "id":"example.map.seed","major":1,"effect":"draft",
    "description":{"zh-CN":"返回地图种子","en-US":"Return a map seed"},
    "inputSchema":{"type":"object","additionalProperties":false,"required":["seed"],
        "properties":{"seed":{"type":"integer","minimum":0,"maximum":4294967295}}},
    "outputSchema":{"type":"object","additionalProperties":false,"required":["seed"],
        "properties":{"seed":{"type":"integer","minimum":0,"maximum":4294967295}}}
}"#.as_bytes()).unwrap();
let mut tools = ToolRegistry::default();
tools.register(spec, |ctx: &ToolContext<'_>, call: &ToolCall| {
    ctx.checkpoint()?;
    Ok(ToolOutput::new(json!({"seed":call.arguments["seed"]})))
}).unwrap();
```

示例中的 `json!` 来自 `serde_json = "1"`。直接使用 JSON 描述的客户端可从 `extensions::LLM_SCHEMA` 获取 [v1 结构契约](../openscp-extension/schema/llm-v1.schema.json)。每个描述符提供独立的输入和输出 Schema。输出 Schema 对应成功回执中的 `outcome.Ok.data`，失败返回 `outcome.Err.code`。适配器可直接使用 `descriptor(locale)` 的工具名、翻译和 Schema。授权范围、修订号和错误诊断由宿主控制。

## 单轮请求和执行边界

1. 宿主实现 `ModelProvider`，在适配器内部管理供应商、连接和凭据。用 `ModelRequest::invoke` 发起单轮请求。请求包含消息、`session.list().cloned().collect()` 产生的授权工具、可选的结构化结果约束和流式开关。仅把文本增量用于展示。
2. 适配器将已完整接收的调用通过 `session.bind` 转成 `ToolCall`。外部调用方已有完整信封时用 `execute_json`。禁止把模型给出的授权、文件路径、命令当作宿主批准。向模型公开的只有 `list()`，`inventory()` 供宿主审查。
3. `ModelResponse` 可以携带工具调用、结构化结果、文本和用量。调用方决定是否执行，再将 `ModelMessage::Assistant` 和对应的 `ModelMessage::Tool` 加入历史。SDK 不循环、不重试、不保存密钥，也不启动 MCP 服务。流程、计费和交互属于应用。
4. 工具 ID 按小写点分段，允许数字和连字符。主版本单独传递，模型侧将点换成下划线并加 `_v<major>`。同一主版本不能重复注册，权限精确匹配 ID、主版本与效果。接口版本、工具主版本和 SDK 版本相互独立。
5. `read`、`draft`、`write`、`build`、`deploy` 独立授权。后三种必须绑定修订号，宿主必须在实际写入事务内比对最新修订。每次调用重新检查范围和授权。撤销使用 `revoke`，更换项目、版本或注册表后创建新的上下文。
6. 执行器只接入受信任的本地处理函数。取消和截止时间采用协作式检查，长任务在计算间隙和写入前调用 `checkpoint()`。超时、取消、返回值不合规或 panic 不能证明外部副作用已回滚。失败后先由宿主核对实际状态。
7. 单个信封上限 256 KiB。Schema 根节点必须是封闭对象，支持嵌套对象、有界数组、字符串及其枚举、布尔、带上下限的整数和数值。最多嵌套 12 层，未知关键字、重复 JSON 键和额外参数均拒绝。大数据留在宿主，只返回不透明产物 ID。警告与领域错误使用稳定代码，原始详细诊断保留在宿主。
