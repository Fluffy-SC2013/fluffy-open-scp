# OpenSCP SDK 接口索引

第三方 Rust 代码直接依赖 `openscp-sdk`，使用下表的模块与原生类型。模型通过宿主授权的工具调用同一实现。SDK 0.4.0 提供 `llm` 和 `llm-offline`，工具主版本均为 1。已有默认 feature 和原生路径保持不变。

## 选择调用入口

每行覆盖该顶层模块的全部子接口。LLM 列只列出 SDK 实际提供的工具，未列出的函数全部保留给代码调用。表中工具均为第 1 主版本，默认未授权。未标明效果的工具为只读。根类型 `Error`、`Result`、`ResourceId` 由 Rust 调用方使用。

| 模块 | 第三方代码使用的 Cargo feature | 原生用途 | LLM 工具或宿主职责 |
|---|---|---|---|
| `format` | 始终可用 | 文件签名识别 | `openscp.format.probe` |
| `package` | package | DBPF 包读写 | `openscp.package.search`、`openscp.package.summary` |
| `resource` | package | TGI 校验、资源与可选材质配置 | `openscp.resource.identity`、`openscp.resource.inspect`、`openscp.resource.instance-lod`、`openscp.resource.preview-property`、`openscp.resource.build-property-overlay` (build) |
| `properties` | properties | 属性、地图状态和编解码 | `openscp.properties.inspect`、`openscp.properties.locale`、`openscp.properties.references`、`openscp.properties.semantic`、`openscp.properties.value` |
| `rw4` | rw4 | 模型和材质 | `openscp.rw4.material`、`openscp.rw4.mesh`、`openscp.rw4.sections`、`openscp.rw4.texture` |
| `argscript` | argscript | 脚本解析 | `openscp.argscript.analyze`、`openscp.argscript.split`、`openscp.argscript.symbol` |
| `map` | map，原生地区读取另加 properties | 交通路径与离线地图 | `openscp.map.camera`、`openscp.map.city-plots`、`openscp.map.city-zoom-key`、`openscp.map.coastal-preview`、`openscp.map.decode-routes`、`openscp.map.height-summary`、`openscp.map.list-regions`、`openscp.map.plan-expansion`、`openscp.map.region`、`openscp.map.resource-brushes`、`openscp.map.resources`、`openscp.map.transport-entry`、`openscp.map.validate-routes`、`openscp.map.water`、`openscp.map.build-coastal` (build)、`openscp.map.build-region` (build)、`openscp.map.build-registry` (build)、`openscp.map.build-routes` (build) |
| `building` | package + properties | 建筑身份及父链 | `openscp.building.core`、`openscp.building.menu-anchor` |
| `save` | save | 存档读取与交换 | `openscp.save.clock`、`openscp.save.grids`、`openscp.save.inspect`、`openscp.save.metadata`、`openscp.save.population`、`openscp.save.resources`、`openscp.save.sample`、`openscp.save.snapshot-name`、`openscp.save.wind` |
| `save_editor` | save-editor | 有限存档修改 | `openscp.save-editor.brush`、`openscp.save-editor.preview-cells`、`openscp.save-editor.build-cells` (build) |
| `save_context` | save-context | 安装、身份、地区绑定 | `openscp.save-context.group` |
| `protocol` | protocol | 消息编解码 | `openscp.protocol.inspect-frame` |
| `replay` | protocol | 离线消息回放 | `openscp.replay.inspect` |
| `distribution` | distribution | SCMOD、安装和回执 | `openscp.distribution.check-fields`、`openscp.distribution.files`、`openscp.distribution.inspect`、`openscp.distribution.validate-manifest`、`openscp.distribution.verify` |
| `visual` | visual | 场景数据 | `openscp.visual.building40-slot`、`openscp.visual.city`、`openscp.visual.scene` |
| `restoration` | restoration | 城市还原 | `openscp.restoration.overview` |
| `hdpack` | hdpack | 高清纹理包 | `openscp.hdpack.inspect` |
| `save_visualization` | save-visualization | 存档可视化 | `openscp.save-visualization.thumbnail` |
| `native_render` | native-render | GPU 绘制 | 仅代码 |
| `display` | 始终可用 | 显示与帧统计 | `openscp.display.analyze` |
| `launch` | launch | 启动计划、进程启动 | `openscp.launch.check-traces` |
| `extensions` | extensions | 扩展清单、能力匹配 | `openscp.extensions.inspect-manifest`、`openscp.extensions.inspect-result`、`openscp.extensions.validate-tool` |
| `extension_host` | extension-host，内置工具另加 llm | 原生 CLI、授权执行 | 宿主注册、发现及执行工具，`openscp.artifact.write` (write) |

### 按需启用游戏优化

- 同时打开 `extensions` 和 `launch` 后，使用 `extensions::NativeProfile::parse` 解析请求，由 `launch::NativePlanner` 对已验证的 EA Windows x86 目标授权、预览和准备启动。可单选寻路加速、连续日照、水面、玻璃和云层。未授权的能力不会启用。该入口只支持隔离的新进程。详见[原生配置](native-profile/README.md)。
- `ui-fast` 提供 `resource::UiFastProfile`，默认 `Off`。`ui-fast-installed` 另提供 `distribution::UiFastInstallation`，按宿主传入的完整加载顺序生成 UI 包。更换地图或面板后请使用新输入，遇到未知脚本必须保留冲突。详见[UI Fast](README.md#ui-fast-33-启动器接入)。
- 上述开关由 Rust 宿主管理。MCP 的 `openscp.launch.check-traces` 只检查记录。模型授权不提供游戏启动、运行库挂载或部署权限。
- 直接调用独立地图编译器还需显式依赖 `sc-map = "=0.12.0"`。使用 `llm-offline` 工具时 SDK 已接入该依赖。

### 第三方代码直接调用

```rust
use openscp_sdk::format::{Format, probe};
assert_eq!(probe(b"DBPF").unwrap(), Format::Dbpf);
```

### 通过模型工具调用同一能力

```toml
[dependencies]
openscp-sdk = { version = "=0.4.0", default-features = false, features = ["llm"] }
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

## 离线工具与输入范围

`llm` 保留轻量入口，提供文件头识别，并按原有 feature 开放 TGI 和交通校验。启用 `llm-offline` 后，`sdk_tools()` 提供 29 项无文件依赖的只读工具。宿主通过 `sdk_tools_for` 为指定范围绑定输入后，最多再注册 36 项只读工具。另有 6 项构建工具和 1 项写入工具需要使用下文的构建入口。所有入口都默认零授权。更换输入或范围时重建注册表和上下文。

```rust
# #[cfg(feature = "llm-offline")]
# {
use openscp_sdk::{extension_host::{OfflineInputs, sdk_tools_for}, extensions::ToolEffect};
use std::time::{Duration, Instant};

let inputs = OfflineInputs { asset: Some(b"DBPF".to_vec()), ..Default::default() };
let tools = sdk_tools_for("demo", inputs).unwrap();
let mut session = tools.context("demo", None, Instant::now() + Duration::from_secs(30));
session.grant("openscp.resource.inspect", 1, ToolEffect::Read).unwrap();
let call = session.bind("openscp_resource_inspect_v1", "c1", br#"{"resource":"asset"}"#).unwrap();
assert_eq!(session.execute(&call).outcome.unwrap().data["bytes"], 4);
# }
```

- `package` 绑定单个 DBPF，供包搜索、建筑、模型、PROP 和地区工具使用。`asset` 绑定单个资源的字节，也可用于独立交通路径解码。资源选择器 `resource` 接受 `asset` 或完整的十六进制 TGI，例如 `00B1B104:00000001:00000002`。参数中的数字 ID 使用十进制。模型无法提供本机路径。
- `save` 绑定已解析的 EGB。场景还原和 PNG 缩略图还需要 `package` 中的地图，`sources` 按宿主给定顺序提供额外模型来源。`scmod` 和 `hdpack` 分别绑定 SCMOD 和 OpenSCP 高清纹理档案的字节。
- 分页工具的 `offset` 默认从 0 开始，每页至多 64 行，根据 `total` 和已返回的行数继续取数。PROP 的 `valueJson` 保留原生值的序列化结构。包属性和存档单元格修改只在内存副本上试算，返回差异后丢弃副本。
- `openscp.map.coastal-preview` 接受无符号 32 位种子，生成 8192 米海岸地形并返回水域占比及 16×16 高度采样。上述只读工具不创建项目、不写文件、不安装模组、不启动游戏或外部进程、不访问运行中的程序。GPU 窗口与进程控制保留给原生宿主。

## 宿主授权构建与另存

启用 `llm-offline`。原有 `sdk_tools()` 和 `sdk_tools_for()` 仍然只注册读工具。`sdk_tools_with_builds` 在相同读工具之外按绑定和目标类型注册构建器。构建只在内存生成候选产物，写入需要单独授权。宿主可以只提供构建能力。

```rust,no_run
# #[cfg(feature = "llm-offline")]
# {
use openscp_sdk::{
    extension_host::{BuildBindings, CoastalSources, OfflineInputs, sdk_tools_with_builds},
    extensions::ToolEffect,
    properties::region_authoring::RegionLocale,
};
use std::{path::Path, time::{Duration, Instant}};

let root = Path::new("D:/input/SimCityData");
let mut bindings = BuildBindings::new("draft-7");
bindings.coastal = Some(CoastalSources::open(
    root, &root.join("Locale/en-us/Data.package"), RegionLocale::EnUs,
).unwrap());
bindings.output = Some("D:/exports/coast.package".into());
let live_revision = bindings.revision.clone();
let tools = sdk_tools_with_builds("project", OfflineInputs::default(), bindings).unwrap();
let mut ctx = tools.context("project", Some("draft-7"), Instant::now() + Duration::from_secs(120));
ctx.grant("openscp.map.build-coastal", 1, ToolEffect::Build).unwrap();
let build = ctx.bind("openscp_map_build-coastal_v1", "c1", br#"{"seed":523}"#).unwrap();
let artifact = ctx.execute(&build).outcome.unwrap();

// 宿主核准候选产物后再授权写入，模型不能指定文件名。
ctx.grant("openscp.artifact.write", 1, ToolEffect::Write).unwrap();
let args = serde_json::json!({"artifactId":artifact.artifacts[0]});
let write = ctx.bind("openscp_artifact_write_v1", "c2", args.to_string().as_bytes()).unwrap();
let receipt = ctx.execute(&write).outcome.unwrap();
assert_eq!(receipt.data["verified"], true);

// 宿主更新修订号时，在同一个写锁中置换版本。新版本需要重新绑定。
*live_revision.write().unwrap() = "draft-8".into();
# }
```

- 一个注册表对应一个输入快照和一个内存产物槽，最多 128 MiB。输入映射在使用期间必须保持不变。每次获准开始构建时丢弃旧候选，构建失败不回退。并发构建或写入返回 `artifact.busy`。成功写入后清空候选。ID 是内容摘要，只有本注册表当前持有的字节可以被写入。
- 宿主选择不重复的修订号并维护 `BuildBindings::revision`。构建开始、登记候选和发布前均检查范围与修订号，最终发布期间持有版本读锁。授权写入指允许导出当前候选。要对单件产物确认，请由宿主核对摘要，在独立上下文中只授权写入，并停止该注册表上的其他构建。
- `output` 指向可信且已存在的导出目录中的新文件。写入器在同目录创建临时文件，同步、回读并核对 SHA-256。固定半海湾包通过 `verify_coastal_region` 回读。独立地区包核对模板、地块、启动数据、缩放图和从落盘数据重建的卡片。发布时不替换已有目标。模组安装、部署、覆盖存档和游戏运行不在授权范围。取消或超时若与最终发布同时发生，先核对目标和摘要。
- 使用 `openscp.map.build-region` 时同样设置 `bindings.coastal`，按返回的 `mapKey` 管理每张地图的资源身份。可把其他地图的 `Package` 放入 `bindings.regions` 预查冲突。第三方代码通过 `sc_map::multi_city::build_with_artwork` 和 `sc_map::identity::isolate` 直接编译、分配独立身份。
- 生成共享注册包时另建一个 `BuildBindings`，绑定相同的原版来源，将所有需要共同显示的独立包逐个放入 `bindings.regions`（1 至 32 个）。授权 `openscp.map.build-registry`，传入 `{}`，再单独授权导出。宿主维护完整包集合，工具不会扫描安装目录。见[多图示例](https://github.com/Fluffy-SC2013/fluffy-open-scp/blob/dev/native-sdk/crates/openscp-mcp/README.md#自定义地区和多图共存)。
- [MCP 配置和工具参数](https://github.com/Fluffy-SC2013/fluffy-open-scp/blob/dev/native-sdk/crates/openscp-mcp/README.md#构建并保存一张新地图) 说明各类输入、扩展名和半海湾模板的限制。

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

示例中的 `json!` 来自 `serde_json = "1"`。直接使用 JSON 描述的客户端可从 `extensions::LLM_SCHEMA` 获取 [v1 结构契约](https://github.com/Fluffy-SC2013/fluffy-open-scp/blob/dev/native-sdk/crates/openscp-extension/schema/llm-v1.schema.json)。每个描述符提供独立的输入和输出 Schema。输出 Schema 对应成功回执中的 `outcome.Ok.data`，失败返回 `outcome.Err.code`。适配器可直接使用 `descriptor(locale)` 的工具名、翻译和 Schema。授权范围、修订号和错误诊断由宿主控制。

## 单轮请求和执行边界

1. 宿主实现 `ModelProvider`，在适配器内部管理供应商、连接和凭据。用 `ModelRequest::invoke` 发起单轮请求。请求包含消息、`session.list().cloned().collect()` 产生的授权工具、可选的结构化结果约束和流式开关。仅把文本增量用于展示。
2. 适配器将已完整接收的调用通过 `session.bind` 转成 `ToolCall`。外部调用方已有完整信封时用 `execute_json`。禁止把模型给出的授权、文件路径、命令当作宿主批准。向模型公开的只有 `list()`，`inventory()` 供宿主审查。
3. `ModelResponse` 可以携带工具调用、结构化结果、文本和用量。调用方决定是否执行，再将 `ModelMessage::Assistant` 和对应的 `ModelMessage::Tool` 加入历史。SDK 不循环、不重试、不保存密钥，也不启动 MCP 服务。流程、计费和交互属于应用。
4. 工具 ID 按小写点分段，允许数字和连字符。主版本单独传递，模型侧将点换成下划线并加 `_v<major>`。同一主版本不能重复注册，权限精确匹配 ID、主版本与效果。接口版本、工具主版本和 SDK 版本相互独立。
5. `read`、`draft`、`write`、`build`、`deploy` 独立授权。后三种必须绑定修订号，宿主必须在实际写入事务内比对最新修订。每次调用重新检查范围和授权。撤销使用 `revoke`，更换项目、版本或注册表后创建新的上下文。
6. 执行器只接入受信任的本地处理函数。取消和截止时间采用协作式检查，长任务在计算间隙和写入前调用 `checkpoint()`。超时、取消、返回值不合规或 panic 不能证明外部副作用已回滚。失败后先由宿主核对实际状态。
7. 单个信封上限 256 KiB。Schema 根节点必须是封闭对象，支持嵌套对象、有界数组、字符串及其枚举、布尔、带上下限的整数和数值。最多嵌套 12 层，未知关键字、重复 JSON 键和额外参数均拒绝。大数据留在宿主，只返回不透明产物 ID。警告与领域错误使用稳定代码，原始详细诊断保留在宿主。
