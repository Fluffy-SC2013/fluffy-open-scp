# OpenSCP Native Rust SDK

**[第三方 Rust 调用与 LLM 工具对照表](INTERFACES.md)** 覆盖所有顶层模块，附原生调用、模型调用和自定义工具注册示例。
SDK 0.4.0 可选轻量的 `llm`，或启用 `llm-offline` 并用 `sdk_tools_for` 绑定离线输入。模型调用只开放宿主明确授权的工具，默认不联网、不连接模型、不启动 MCP 服务。
使用 `sdk_tools_with_builds` 可按修订号分别授权内存构建和新文件导出。
外部客户端可独立启动 [openscp-mcp 本地 stdio 服务端](https://github.com/Fluffy-SC2013/fluffy-open-scp/blob/dev/native-sdk/crates/openscp-mcp/README.md)，复用相同的注册表和执行器。

[原生能力配置](native-profile/README.md) 说明如何按次开启寻路加速、连续日照、水面、玻璃和连片云层。UI Fast 使用单独的启动配置，默认关闭。

[社区基础设施架构与模块边界](https://github.com/Fluffy-SC2013/fluffy-open-scp/blob/dev/native-sdk/crates/openscp-sdk/ARCHITECTURE.md)

可选 `extensions` feature 导出 `openscp_sdk::extensions`，提供社区扩展清单、
能力兼容判断和无副作用 CLI 执行计划。另启用 `extension-host` 可通过
`openscp_sdk::extension_host` 授权并监督原生 CLI，验证日志、结果及产物。扩展清单调用外部 MCP/RPC 的客户端适配器尚未实现。
扩展接口随 0.3.3 提供；完整边界见 openscp-extension 和 openscp-extension-host 的包内 README。

[0.1.0 发布范围与闸门](https://github.com/FluffyChi-Xing/fluffy-open-scp/blob/sdk-v0.1.0/docs/native-sdk-0.1.0-release.md) 定义首发交付与验收。

基于真实下游的 API 与职责划分见 [Simoder 负载合同](https://github.com/FluffyChi-Xing/fluffy-open-scp/blob/sdk-v0.1.0/docs/native-sdk-simoder-workload.md)。

`openscp-sdk` 为社区 Rust 工具提供统一格式入口，复用现有解析器。
当前 SDK 版本为 0.4.0。请以包清单核对版本，并提交消费端的 Cargo.lock。

### 0.4.0 发布核验

维护者使用当前稳定版 Rust 和 Python 3.11 或更高版本。在 SDK 分支根目录运行
`python scripts/check_sdk_release.py`，通过临时注册表从实际 `.crate` 安装并测试轻量 LLM、
按需启动和完整离线组合。脚本核对版本和 SHA-256，清单位于
`tmp/sdk-release-日期/check-*/package/SHA256SUMS`。此步骤不会上传包。

正式发布时按以下顺序逐个发布，等注册表可解析上一项后再继续。
先发布 `dbpf`、`rw4`、`sc-properties` 和 `sc-map`，再发布 `openscp-extension`、
`openscp-extension-host`、`sc-launch`、`sc-save`、`scmod-install`，最后发布 `openscp-sdk`。
地图库的公开归档不含桌面端 8 km 运行库。独立 MCP 使用 Windows x64 上的
`python scripts/package_sdk_mcp.py` 生成 ZIP、最小授权示例和校验文件，单独交付。

### 地图数据

地图工具可单独启用 `properties`，使用 `properties::region_state::read_state`
读取解压后的 EcoGame 数据，以 `edit::patch_maps` 按环境编号局部修改格网。
`write_state` 只适合生成合成数据，不能保真重写已有存档。
仓库 examples/scmap 中的 scmap 是 Cargo 依赖别名。完整地图编辑器未随 SDK 分发。

For offline EcoMap access, use the following dependency and import
`scmap::properties::region_state`. The input to `read_state` is a decompressed
EcoGame record. Use `edit::patch_maps` for localized edits on a copy.
Do not use `write_state` to round-trip existing saves.

```toml
[dependencies]
scmap = { package = "openscp-sdk", version = "=0.4.0", default-features = false, features = ["properties", "map"] }
```
### Offline map API

With defaults disabled, `map` alone exposes `scmap::map::transport`. Pass
`&[Route]` to `encode_paths` for per-segment chords or `encode_paths_smooth`
for shared C1 interior tangents and endpoint chords. Split at junctions first.
Exact XYZ matches weld across routes, including signed zero. Limits are 4096
routes, 65536 input vertices and four incident half-edges per point.
Use `encode(routes, Tangents::Smooth)` for typed errors. `decode_paths` validates
standalone sections from either encoder. For complete EcoGame records use
`read_state` instead.

With both features, `scmap::map::native` exposes `Package::open`, `list_regions`,
`height_field`, `region_visible_size`, `sea_level`, `ed_layers`, `city_plots`,
`parse_region_templates` and `curves_from_static_unit`. Pass the terrain group
to raster readers and the numeric ID string to `city_plots`. The latter uses
2048 m retail boxes unless given a simulation script with a PlayArea override.
Sea level is the original float in metres. Absent metadata stays optional.
Static curves use the scaled XYZ transform and preserve native entry IDs.

现有四库的直接依赖继续可用。也可通过发布标签或完整 Git revision 固定源码。

```toml
[dependencies]
openscp-sdk = "0.3"
```

```rust,no_run
use openscp_sdk::{Result, package::Package, properties::PropertyFile};

fn inspect(path: &std::path::Path) -> Result<()> {
    let package = Package::open(path)?;
    for entry in package.entries() {
        if entry.id.type_id == 0x00b1b104 {
            let payload = package.read(entry)?;
            let properties = PropertyFile::parse(&payload)?;
            println!("{}: {} properties", entry.id, properties.values.len());
        }
    }
    Ok(())
}
```

## ArgScript

启用 `argscript` 后使用 `openscp_sdk::argscript`；也可直接依赖独立包 `sc-argscript`。
提供统一 Parser API、数值表达式、参数规范、预处理与 ER2 领域 IR；原生 ERZ 编译仍为受限实验子集，完整迁移和真实语料编译验收待完成。
包内 README 与 DESIGN.md 记录已实现范围和 Python 研究能力的 Rust 迁移设计。

## 功能与 API 合同

### Related resource identity / 任意关联 Property 身份（源码新增 API）

`building::related::RelatedIndex` 接受宿主按实际覆盖顺序去重的 Property、已核实的模拟 Unit
和创建锚点。一次建索引后，可批量解析菜单、本体、外观、状态、继承变体和显式装配子单元。
它沿实际引用工作，不按 Group 白名单或名称猜测；状态表的零 Group 按该 Lot 的 Group 解释。
返回 `Resolved`（完整本体 TGI、证据链、共享组件标志）、`Ambiguous`、`Unmapped`、
`Missing` 或 `InvalidInheritance`。读取资源成功不代表有独立模拟对象或已支持修改。

With `package,properties`, `building::related::RelatedIndex` indexes effective Property resources,
verified simulation Units and creation anchors supplied by the host. The same index resolves
menus, graphics states, inherited variants and explicitly assembled children without a Group
allowlist. Symbolic state groups are relative to their Lot, never global instance searches.
Results distinguish proven ownership (with witnesses), ambiguity, unanchored resources,
missing resources and invalid inheritance. Resolution does not authorize arbitrary edits.

### Building identity / 建筑核心身份（源码新增 API）

启用 `package,properties` 后，`building::resolve_core` 沿完整 TGI 的父链查找最近的
`CreationAnchor`，返回核心身份、来源证据和已读取链。用 `building::menu_anchor`
从**已确认是放置菜单的资源**读取其完整创建目标（`0x0975695F`），再把锚点和宿主的有效包
解析器交给 `resolve_core`。解析器负责包覆盖顺序，SDK 不搜索同 instance 的替代资源。

With `package,properties`, `building::resolve_core` follows exact parent TGIs to the nearest
proven `CreationAnchor`. Hosts supply effective resource lookup and authoritative catalog
anchors. `building::menu_anchor` extracts the creation target from a resource the host has
already identified as a placement menu. The result includes provenance and the traversed chain.

原版菜单可省略目标 Key 的 type/group。对此使用 `resolve_menu_anchor(menu, file, units)`，
`units` 必须是宿主已识别的模拟 Unit 目录，不是全体 PROP。省略 group 时只接受唯一候选；
多个不同 TGI 返回 `MenuResolution::Ambiguous`，不会挑第一个。显式 group 必须完全匹配。
简单 `menu_anchor` 不绑定省略 group 的键；父继承引用始终保留完整 TGI。

Retail menus may omit type/group in their creation key. Use `resolve_menu_anchor` with a verified
simulation Unit catalog. An omitted group binds only to one distinct candidate; conflicting TGIs
return `MenuResolution::Ambiguous`. Explicit groups match exactly. Parent references never fall
back to instance lookup. The read-only `building_identity` example accepts packages in explicit
low-to-high priority and reports resolved and unresolved counts; it does not infer game load order.

共享继承根不是建筑本体。没有创建锚点时返回 `Unanchored`；RCI 等没有菜单入口的建筑
需要宿主提供其注册目录的身份依据，不能凭分组号或最顶层父类猜测。缺包、循环、非法
父引用、深度上限分别报告，读取错误原样传回。接口只读，不展开或改写继承数据。

A shared root is not a building. Unregistered chains return `Unanchored`; growable RCI and
other non-menu assets require verified registration anchors from the host. Missing resources,
cycles, invalid parents and depth limits remain distinct outcomes. Lookup errors propagate;
the API never flattens or rewrites source properties. This is not an automatic game-wide catalog.

| Feature | 公共入口 | 默认 |
|---|---|---|
| 无需 feature | `format::{probe, Format}`、`Error`、`Result` | 是 |
| `package` | `package` 模块、根目录 `ResourceId` | 是 |
| `properties` | `properties` 模块，含 PROP 编解码、继承、locale 与 debug_tools | 是 |
| `rw4` | `rw4` 模块 | 是 |
| `distribution` | `distribution` 重导出 scmod，清单与有界 SCMOD 读写校验及 `distribution::install` | 否 |
| `protocol` | `protocol` 重导出 sc-protocol，WS 应用报文与 Content-MD5 表示 | 否 |
| `save` | `save` 重导出 sc-save，raw/gzip 状态头与地图的有界只读解析 | 否 |
| `save-editor` | `save_editor`，单 EGB 资源格补丁及现有笔刷、风向接口（启用 save/properties） | 否 |
| `launch` | `launch`，显式启动计划、按 Box ID 载入请求与 Windows 进程拉起 | 否 |
| `extensions` + `launch` | `extensions::NativeProfile` 和 `launch::NativePlanner`，按次选择已授权的能力 | 否 |
| `llm` | `extension_host::sdk_tools`、v1 消息和宿主授权 | 否 |
| `llm-offline` | `sdk_tools_for` 与 `sdk_tools_with_builds`，绑定文件和可选的只创建导出 | 否 |
| `ui-fast` | `resource::UiFastProfile`，按启动配置生成 UI 优化包或返回撤包指令，启用 package 与 launch | 否 |
| `ui-fast-installed` | `distribution::UiFastInstallation`，从当前安装的有序资源集合合成 UI 包，启用 ui-fast 与 distribution | 否 |

### UI Fast 3.3 启动器接入

Dawn 等宿主使用 `ui-fast-installed`，按安装保存一份配置，在下次冷启动前应用。SDK 默认关闭。
动态入口从本地原版脚本和本次生效的 MOD 生成候选包，无需 V3.2 文件。
旧入口 `UiFastProfile::compose(&carrier)` 保留给已有的固定基包调用方。

| 配置 | 宿主操作 |
|---|---|
| `{"mode":"off"}` | 收到 `None`，核验并撤下由宿主管理的 UI Fast 包，保留其它 MOD |
| `{"mode":"baseline"}` | 动态入口在当前资源上应用截至 3.2 的优化。旧入口返回原始 V3.2 字节 |
| `{"mode":"custom","reactive":true,"controls":true,"numbers":true}` | 分别控制派生值更新、行内控件索引、数字模板缓存。三项全关等同 baseline |

1. 宿主完成 MOD 启用和排序后，提供完整包路径列表，优先级从高到低，包含原版包。用上一次回执中的路径和 SHA-256 排除唯一的自管包。第一次使用时传 `None`。不要按文件名前缀排除，也不要假定目录遍历顺序就是优先级。
2. 由宿主独占部署操作，先构建并核验候选包。调用 `launch::process::ProcessScanner::for_installation(root)?.ensure_stopped()?`，运行中或状态不明时保留配置到下次启动。EA 委托启动也使用此流程，避免依赖环境变量透传。
3. 比对上次部署回执的文件名、摘要和资源加载顺序，归档原包后仅挂载一份候选包。回读失败则恢复原包并停止启动。关闭时同样检查身份，禁止按通配符删除。宿主记录生效配置和 SHA-256 后按原方式启动。

此开关只管理 UI 包，保留独立的 `OPENSCP_LOAD_UI_MS` 设置。切换时不向已运行的游戏发送脚本或修改进程。当前未改动 Dawn 的设置界面。

#### 动态合成

```rust
use openscp_sdk::{distribution::{UiFastInstallation, UiFastManaged}, resource::UiFastProfile};
use std::path::PathBuf;

fn prepare(paths: &[PathBuf], old: Option<&UiFastManaged>, profile: UiFastProfile)
    -> Result<Option<Vec<u8>>, openscp_sdk::distribution::UiFastSourceError>
{
    if profile == UiFastProfile::Off {
        return Ok(None);
    }
    let snapshot = UiFastInstallation::scan(paths, old)?;
    snapshot.compose(profile)
}
```

非 Rust 宿主可参考[命令行示例](examples/ui_fast.rs)，以 `--features ui-fast-installed` 编译。
示例参数为 `ui_fast profile.json --installed sources.json staged.package`。
清单结构如 `{"paths":["D:/Games/SimCity/SimCityData/SimCity_Game.package","D:/Games/SimCity/SimCityData/SimCity_App.package"],"managed":null}`。
已有自管包时，列表中需包含该路径，`managed` 填写 `{"path":"完整路径","sha256":"上次部署的完整摘要"}`。
输出仅写入不存在的暂存文件。关闭时输出 `detach`，宿主核实原包再撤下。

- `providers()` 记录 Game、SCRUI、Launcher 三个资源的候选文件和解码摘要。每个资源分别选第一份，低优先级的整份脚本仍按游戏原有规则被遮住。SDK 不猜测如何合并两份互相冲突的完整脚本。
- `selection_key(profile)` 只在同一 SDK 构建内复用。用这个键和 SDK 构建号缓存已验收字节，并校验缓存摘要。变更 MOD 或切换配置后重新扫描，发布前再次确认输入未变。即使键相同也应更新来源回执。
- 当前模板支持已核验的 EA 原版、地图和面板脚本组合及四种主菜单脚本。Game 保留原有脚本主体、绑定和命名补丁。游戏脚本模板中的 G、S 字节区间分别来自本机经校验的原版 Game 和 SCRUI。模板只在内存中展开。
- 若出现未知脚本、损坏回执、已占用的 ingame.ui 作用域或旧包身份不符，停止输出并向用户展示冲突。旧包可能基于另一套 MOD，不能静默继续加载它。优先让用户选择按原 MOD 启动或取消。独立作用域依赖 MOD 正确声明，静态回执无法验证任意第三方代码的运行行为。

0.2.0 更新存档显示口径、六类资源参数/PNG 输出和 Windows 进程检测；保留 0.1.2 的 `distribution::install` 安装入口。

迁移：`CitySummary.population` 为游戏展示人口；原始居民统计改读 `residential_agents`。选城卡片资金读 `displayed_simoleons`，`simoleons` 保留原始模拟资金。
`save::resource_output` 提供参数、512×512 PNG 或两者；`launch::process` 提供安装路径匹配的进程扫描与单调时钟观测计时。

0.3.1 的 `launch::process::ProcessScanner::for_installation(root)?.ensure_stopped()`
统一提供按安装目录隔离的写入保护，包含改名地图运行程序。运行其它目录的同名游戏不会
阻止当前目录修改；未知进程身份明确返回错误。`for_executable(exe)` 用于精确程序扫描。
启动器和第三方消费者应调用此 SDK 能力，不再自行维护 tasklist、CIM 或文件名匹配。

0.3.2 通过 `distribution::update` 提供统一 Mod 修订和安装／更新事件，
`distribution::install::archive_install::ArchivePlan::event()` 返回安装计划的判定。
调用 `install_archive_with_event` 在同一事务中更新文件及宿主库存；同一 Mod ID
按原记录更新，不需要先卸载。具体接入和兼容边界见
[更新契约](../../docs/sdk-mod-update-contract-20261206.md)。
distribution 不负责安装或存档语义解析；protocol 不负责联网、登录或生成 server delta。
save 校验 v17/18/20 状态头与 v3/4 地图；单位、路径与后续模拟数据作为未验证尾部保留。
`save::metadata::RegionSummary` 可有界读取 `misc/MetaData` 的区域/城市名称、模板、Box ID/UID、坐标、认领状态、人口、资金和更新时间；统计来源是伴随元数据，不是 EGB。
`SnapshotName` 提供快照文件名时间解析/选择；`bind_snapshot` 绑定槽位并公开元数据与快照 ticks 是否一致，不自动重放增量。更新时间/保存时间不等于累计游玩时长。
经游戏 UI 核对，`RegionSummary.last_played_unix_ms` 按存档卡片取各 Box 的 `updated` 最大值；`joined_unix_ms(user_id)` 按当前用户取 `created` 最小值。城市 `last_played_unix_ms` 仅在 ticks>0 时返回 updated（ticks=0 的 UI 显示刚认领）。
`launch` 只在显式调用 `LaunchPlan::spawn` 时启动进程，构建计划不启动游戏。按城市 `box_id`（非槽位 UID）生成 `-loadBox`；离线直进城市仍需实机验收。官方客户端 URI 由宿主交给 OS 处理，不根据 DLL 文件名推断授权方式。
三个新模块的错误均可通过 `?` 转入 SDK `Error`，保留原始错误链与模块错误码。

只需格式探测时设 `default-features = false`；只读包时再开启 `package`。
`properties` 自身依赖 DBPF、RW4 和 image，因此它不是轻量 PROP-only 构建。
模块重导出原库，`ResourceId` 与 `dbpf::ResourceId` 是同一类型，不复制模型或解析实现。
SDK 正常依赖不包含 Tauri、SQLite、registry 或编辑器；游戏进程启动/扫描仅在显式调用时执行。

`ResourceId` 的三个字段均为 u32；64 位清单 instance 不能无检查地截断。
`Package::read_raw` 返回存储字节，`Package::read` 返回解压后的 payload。
`encode_canonical` 是重新编码，不承诺保留原始 PROP 字节；未编辑或未知资源应保留原字节。
`write_uncompressed_overlay` 生成新的确定性未压缩包，不承诺原包字节一致。
文件映射仍遵循底层 `Package` 合同，调用者需避免读取期间替换或截断文件。

`Error` 为可扩展的组合错误，保留原始 source，`code()` 提供机器可读分类。
各模块仍返回原生错误，不会自动附加来源路径或 TGI，调用方应保留操作上下文。
格式 signature probe 仅探测签名，其原生 `ProbeError` 暂不纳入组合错误。
内存包可用 `package::MemoryPackage::parse(&bytes)` 无临时文件读取，
`read(entry, max_decoded_bytes)` 要求显式单资源解码预算；`read_raw` 借用存储字节。
`parse_with_limits(bytes, MemoryParseLimits)` 在索引分配前限制输入大小及条目数。
`resource::checked_id` 显式拒绝超出 u32 的 manifest instance。
PROP 可通过 `ParseLimits` 限制解析；RW4 尚无统一进程内存预算，尤其不能把
x64 测试结果视为已通过 i686 支持验收。

## 验证

运行仓库根目录的 `python scripts/check_native_sdk.py`，检查 feature 组合、
现有四库回归、独立消费者与正常依赖边界。独立样例仅使用合成数据。
`cargo run -p openscp-sdk --example inspect_package -- <file.package>` 可只读列出索引。

初始验证（2026-11-28）：Windows x64 的全部八种 feature 组合和独立消费者测试，
Windows i686 的独立消费者三项测试均通过。四库回归有一项已有 ignored 测试；
部分真实游戏数据测试在缺少本地数据时会提前返回，不作为可移植 fixture 验收。
Windows/Linux CI 均已通过，Windows 额外运行 i686 消费者。

Simoder 可保留 `simoder-formats` 门面，逐步把 import 改为 SDK 模块；其宿主配置、
激活状态与运行期语义仍由 Simoder 持有。本轮不改其固定 revision，也不宣称已完成
Simoder x64/i686 升级验收。UI 移植、包冲突扫描、建筑构建与运行期热加载留待独立实现。


## Forward-compatible Mod installation (0.3)

`content_kinds` is descriptive, open metadata. `camera`, `picture-filter` and
namespaced future categories roundtrip unchanged. Existing enum variants remain;
consumers must allow `ContentKind::Other(String)` and use `as_str()` for display.
Do not maintain a category allowlist or route installation from these values.

All hosts call the same `archive_install::{prepare_archive, install_archive}`.
Deployment follows `files[].target`, `kind`, `install_policy` and `naming_policy`.
For native packages, use `content-addressed` or `priority:N` (0–65535, lower first).
Priority names are bounded, hash-owned `000_NNNNN_OpenSCP_<sha256>.package` files;
a manifest cannot supply an arbitrary destination path. New priority numbers and
Mod names require no SDK update. Old map/filter policies remain supported.

Unknown optional `extensions` are retained and do not select an install path.
Unknown required features or a truly new executable/file-format capability fail
explicitly. The SDK does not execute author-supplied hooks or pretend to implement
an unknown required capability. Runtime/save routing, receipts, byte verification
and rollback retain the same semantics for known and future classifications.

A consumer migration to 0.3 is needed once. Afterwards newly authored Mod types
using this existing native/save contract do not require recompiling that consumer.

## Identity-scoped local saves (0.3.3)

Enable `save-context` and use `openscp_sdk::save_context` when multiple game
instances share a Games root. See [the integration contract](SAVE_CONTEXT.md).
`Instance::resolve` returns `Resolved`, `Unknown`, `Ambiguous` or `Conflict`.
Only a resolved `Context` can scan regions, preview a city, construct its launch
plan, or prepare a save import/update. No unresolved result merges identities.

Hosts supply a verified group binding for the selected executable, game-data root,
Games root and launch user ID. Configuration evidence includes the exact source
digest; a changed source invalidates existing contexts. The SDK does not yet decode
native account configuration or infer which account owns a hexadecimal directory.
An explicit binding scopes local inspection; it is not proof that a running game
uses that binding. Re-resolve when the host's active-account/session evidence changes.
An explicit browsing binding alone cannot create a city launch plan; verified
configuration or observed game-access evidence is required for that operation.

## Prebuilt runtime archives (0.3.4)

The distribution feature uses scmod-install 0.2.2. SCMOD archives declare
`org.openscp.bundled-runtime` version 1 and carry their precompiled map executable
and shared UI dependencies. Consumers use the existing archive installer and
`effective_executable`; installation performs no runtime compilation. Older
runtime-bearing archives must be rebuilt in OpenSCP. ArgScript APIs are available
through the optional `argscript` feature and the registry crate sc-argscript 0.1.0.

## Native maps without executable dependencies

OpenSCP SDK 0.3.5 / scmod-install 0.2.3 advertises bundled-runtime capability 1.1.0. Native map dimensions do not imply an EXE requirement. Data-only maps bundle their shared UI with `runtime: null`; installation neither reads nor generates an EXE. Explicit legacy executable-runtime declarations still receive their existing validation. Consumers such as Dawn must upgrade before accepting capability `>=1.1.0 <2.0.0`.

## Native 8K R7 compatibility (0.3.9)

Distribution uses scmod-install 0.2.7, accepting the pinned R7 runtime while
retaining R5/R6 archives. Runtime upgrades never downgrade a newer trusted DLL.

## Native 8K R8 compatibility (0.3.10)

Distribution uses scmod-install 0.2.8, accepting the pinned R8 runtime
(`openscp.native-8k/2026-12-11-r8`, cached D3D9 pixel shader twins and 9-tap
branchless terrain stamp shader) while retaining R5/R6/R7 archives.

## 静态绘制输入和离线回放

以下接口按需启用。默认功能保持不变。独立消费者位于
`crates/openscp-sdk/tests/consumer`，在该目录中运行以下命令。

```sh
cargo run --locked --features visual --example draw_list -- model.package textures.package
cargo run --locked --features protocol --example replay
```

### visual

实现 `visual::Catalog` 提供生效资源目录。由宿主决定包优先级，按完整 TGI 和
`Source.origin` 读取解压后的字节。示例取首包中的模型，相同 TGI 由靠前的包提供，
可设置环境变量 `MODEL_TGI` 按十六进制 `TTTTTTTT:GGGGGGGG:IIIIIIII` 筛选。
生产宿主应在目录中建立 instance 到候选 TGI 的索引，并限制每次读取的资源大小。

`visual::scene(model, &catalog)` 解析一个静态 RW4，按 mesh section 排序。
`scene.manifest.iter().zip(&scene.meshes)` 逐项对应。稳定键为模型 TGI 和 mesh section。
顶点保留模型原始单位、Z 向上，默认变换为列主序单位矩阵。每三个局部索引组成一个三角形。
场景拥有几何和绑定数据。纹理按完整来源延迟回读，`Asset::bytes` 校验解压载荷 SHA-256。
`Format.pixel` 分别采用 RW4 texture type 或 Raster pixel format。宿主需保持来源可读。

未绑定、缺失、多义、损坏和可读纹理分别报告。无法识别的材质保留 Raw。
网格损坏或绑定不完整时整体返回错误。调用 `Error::code()` 获取稳定错误码。
`Catalog::role` 默认返回 Unknown。仅在已验证模型和着色器用途时使用
`building40(slot)`。相同 shader ID 也可能用于其他资产。

`scene.replacement(&catalog, mesh, slot, candidate)` 为单个绑定生成只读替换记录。
要求来源仍然唯一且哈希匹配，候选保持相同语义、容器、像素格式和宽高比，分辨率更高。
仅允许明确识别的漫反射、法线和内景，Raster 替换限原始 BGRA。清单记录模型、原图和
候选哈希。调用方可在打包前用 `candidate.bytes(&catalog)` 再验哈希。
此接口不写包、不约定 GPU 布局，也未声明 GBV1 或 SC13HDP1 二进制兼容性。

### protocol

`replay::play` 依次借用完整、已去掩码的应用消息。每条记录带相对时间和方向。
时间允许相等。回调按输入顺序同步执行，无等待。限制条数、单条及累计字节数，
字节数包含消息 ID。首个错误终止回放，返回从零开始的序号和错误码，保留已执行的回调。
未知消息原样透传。示例验证双向消息的编码回读，不建立网络连接。

### hdpack（OpenSCP 预览格式 OSCPHD01）

可选功能 `hdpack` 包含 `visual`。一个归档绑定一个静态模型，独立于原始 package。
社区 SC13HDP1 的字节布局和互操作性尚未验证。本格式仅供 OpenSCP 消费者试用。

1. 用 `visual::scene` 取得模型，再按 mesh 和 slot 调用 `Scene::replacement`。
2. 给 `hdpack::write` 提供从零开始的空输出、模型来源、目录、提案切片和 `Limits`。
   写入时重新解析模型并核对提案，按 mesh 和 slot 排序。重复绑定报错。
   出错时丢弃部分输出。宿主负责限制目录读取，使用临时文件并在回读成功后发布。
3. 用 `hdpack::Archive::open` 打开可定位的输入流。`entries()` 提供偏移、长度和身份。
   用来自当前可信目录的新场景调用 `texture(&scene, mesh, slot)`。
   无覆盖返回 None，绑定变化、哈希不符和不兼容格式返回错误。每次取回整张纹理载荷，
   包括原始容器。目录变化后需重建场景。按需校验意味着完整验收须遍历所有绑定。

所有整数均为小端。TGI 为 type、group、instance 三个 u32。哈希均为 SHA-256 原始 32 字节。
不记录本机路径。哈希用于完整性检查，不能证明作者身份。调用方必须配置条目数、
单纹理及整包字节上限，读取单张纹理所需内存受该纹理大小影响。

| 顺序 | 字节数 | 内容 |
|---|---:|---|
| 文件头 | 56 | ASCII OSCPHD01、模型 TGI、解压后的模型哈希、u32 条目数 |
| 纹理区 | 可变 | 按索引顺序连续存放解压后的候选资源，无填充 |
| 索引 | 每项 106 | mesh u32、材质 section u32、槽 u8、用途 u8、原图 TGI 和哈希、候选 TGI 和哈希、载荷长度 u64 |
| 校验 | 32 | 文件头与索引顺序拼接后的哈希 |

用途编号 1、2、3 依次表示漫反射、法线、内景。首项偏移为 56，后续偏移按 u64 长度累加。
当前版本不含 Mip 分块、显存驻留或游戏加载器。

在 tests/consumer 目录中，用已确认的 Building40 模型及同包槽 2 法线资源运行独立示例。
输出必须为新文件。示例合成双倍尺寸的平坦法线用于验证，不能作为画质增强素材。

```sh
cargo run --locked --features hdpack --example hdpack -- INPUT.package 2F4E681B:00000000:7F15533F 5 2F4E681C:00000000:9ABBD7C4 OUTPUT.oscp-hd
```

### visual::timeline

每次进城创建新的 Timeline<T>，用同一单调时钟发布带有 tick 的 Snapshot<T>。
pair(at) 提供最近两个样本的只读引用和限制在 0 到 1 的插值系数。
消费方自行选择呈现延迟，超出区间时保持端点。暂停可重复 tick，计数回退或
时间不递增时拒绝样本。ticks_per_second 表示整个观察窗口的平均模拟速率。
该接口不提供跨进程共享内存或 GBV1 兼容性。

在正版城市已加载时，probes/runtime/retail_tick_sample.py PID OUTPUT.csv
通过现有只读探针重新定位当前渲染城市。默认采集 30 秒，每行是经过的纳秒和模拟 tick。
在独立消费者目录执行 cargo run --locked --features visual --example tick_rate，
将 CSV 接到标准输入。模拟速率与 DXVK 显示的呈现帧率应分别记录。

### visual::playback

每个城市会话用首个 `Snapshot<World>` 创建一对 `Publisher` 和 `Player`。
发布端用单调时间标记快照，同一 tick 可以重复。换城、读档或计数器重置时重建通道。
通道只保存最近三份不可变快照，读取端可克隆。互斥锁只保护历史队列，
插值和绘制回调在锁外执行。仍被 Frame 引用的历史数据会延迟释放。

每次绘制用 `player.frame(now.saturating_sub(delay), max_gap)` 选择相邻快照。
延迟一个模拟周期可在匀速输入时取得插值所需的后一帧。输入 10 Hz 时这意味着
约 100 ms 延迟，交互镜头可用 `frame.camera(Some(live_pose))` 单独更新。
没有新样本时保持最近姿态，时间跨度超过 max_gap 时保持前一帧直到新样本时间。
调用方可以统计 Exact、Interpolated、Gap、Held 和 BeforeHistory，区分真实样本与补间。

`frame.visit` 按稳定 ID 遍历。实体位置线性插值，旋转沿最短弧插值。
模型切换或实体重生在新快照时间生效。传送或复用 ID 时递增 generation，
镜头切换时递增 cut。通过模型 TGI 找到缓存的静态 Scene，再应用 Pose::matrix()
得到的列主序变换。此接口仅处理刚体位姿，不改游戏帧率、录制设置或 GPU 后端。

在 tests/consumer 下运行 `cargo run --locked --features visual --example visual_playback`。
示例用虚拟时钟将 10、20、30 Hz 合成输入分别采样到 60 Hz，校验 32,768 个实体的位移。
耗时仅含选帧、遍历、变换矩阵及校验和，不含快照生成、实际绘制或上屏。

### visual::city（源码预览）

同时开启 visual、properties 和 save。此版本依赖同一源码树中的
sc-properties::region_state::read_state_with_identity，发布前需要同步发布依赖并更新版本约束。
原有 RegionState 序列化结构不变。请勿用子集写入器回写游戏存档。

1. 用有大小限制的 Save::parse 读取城市 EGB，调用 City::read 指定单位和曲线数量上限。
   返回存档时钟、环境、单位槽号、UID、图形组及状态、原始变换和三次贝塞尔路径。
2. 用 City::prepare 提供单调时间、镜头和宿主的模型解析器。返回的 snapshot 可传入
   playback::channel。按单位键从 scales 取得原始缩放，作用于姿态矩阵的前三列。
   绑定无法确认时返回 None，查看 unresolved。换城或重新加载时重建通道。
   同一类单位可以出现多次。实体键取 UID 高 32 位和槽号低 32 位，不能用单位类型代替。
   切换缩放、瞬移或重用身份时，宿主需切换 generation。
3. 用 City::terrain_8k 从同环境的地图包读取未压缩 F0 资源。限定 TGI
   03E421F0:环境号:8238C400，1024 × 1024，间距 8 米。源于地图包的初始高度场
   不含游玩后的地形编辑。

在独立消费者 tests/consumer 下执行以下命令，输出路径须为新文件。

```sh
cargo run --locked --features city --example city_draw -- CITY.egb MAP.package NEW.html
```

### 独立还原模块 restoration

启用 `openscp-sdk/restoration` 后，使用 `restoration::City::read` 解析存档，
调用 `restoration::overview(&city, &map, &packages, budget)` 获取后端无关的几何数据。
地图须匹配存档环境。返回值包括 257 × 257 地形网格、每条曲线的 16 对线段端点、
单位位置、按模型分组的实例和按单位键记录的未解析原因。budget 限制保留的不同模型
的顶点与三角形数量之和，不限制源文件解码时的峰值内存。

```sh
cargo run --locked --features city --example city_draw -- CITY.egb MAP.package NEW.html SimCityData
cargo run --locked --features city --example city_draw -- CITY.egb MAP.package OTHER.html SimCityDataEP1.package SimCity_Game.package SimCity_Graphics.package SimCity_App.package
```

- 资源包由调用方按优先级排列，同一完整 TGI 取首包。省略资源包时保留点位模式。
- 传入单个目录时，`restoration::package_paths` 仅列出目录直属的普通 .package 文件。
  离线优先级依次为自定义包、EP1、DLC、Game、Graphics、App、其余 SimCity_ 包，
  同层按文件名忽略 ASCII 大小写排序。此顺序不代表游戏实际加载顺序，可传显式列表覆盖。
  Binding 的 root_package、graphics_package 与 Batch 的 package_index 分别定位根属性、
  图形属性与模型来源。示例输出来源统计、已用 TGI 冲突和未解析记录。
- 图形组为零时优先查找 40E1C000。仅当该资源缺失时，在已核对的 DLC0 和 EP1 组
  43F0C000、46F0C000、55F0C000、61F0C000 中要求唯一候选，且首档 RW4 引用
  须与单位实例号一致。非零状态按 0CA5CF4B 与 0CA5CF4A
  两列唯一对应。无状态表时读取静态模型，表中未列出的状态仅在常态明确指回自身时回退，
  非常态回退标记为 normal_preview。重复、缺列和长度不等保留诊断。
  根属性与状态目标分别沿 Parent 逐列继承，按完整 TGI 防环。lod_source 和 lod_package
  标明实际提供所选模型引用的属性与来源包。模型解码失败或超预算时继续尝试其他档。
- overview 优先使用低细节模型。示例使用 facade::inspection，对零图形组的设施及模块优先使用
  高细节网格，其他图形组保留概览策略。带模型时检查视图用 513 × 513 地形网格，
  在模型投影范围附近将遮挡基座的地面采样点降低到存档基准面。这是查看器的近似处理，
  不等于游戏的地基整平结果，不回写存档。
- 每个 Batch 保留来源包下标、共享网格和实例。每个实例包含单位键、绑定链、
  列主序矩阵和世界空间包围盒。宿主可对 Bounds::visible 传入六个朝内的世界空间平面。
- `restoration::facade::inspection(&city, &map, &packages, budget, texture_bytes)`
  返回相同几何和按模型 TGI 索引的 Atlas。每个 Surface 指向合并索引缓冲区的一段，
  maps 按顺序引用参数表、染色图、调色板。只解析 259E950F 六槽材质和组 0 下唯一的
  RW4 或 Raster 资源。缺图、格式不支持或超预算时该段保留灰模。示例为解码后的共享
  贴图与参数表分配 128 MiB 上限，顶点、文件和 GPU 占用另计。
- 同模块的 `inspection_with_normals`，末尾追加独立的法线图预算（128 MiB）。
  传 0 可关闭法线加载。frames 按顶点存储局部法线与切线，normal_map 引用槽 2 的
  线性 RGB 贴图。缺少切线或法线图时保留日间颜色。
- 示例使用 `inspection_with_interiors`，在法线预算后追加 192 MiB 内景预算。传 0 可关闭。
  Surface.interiors 对应槽 3 的窗户遮罩和槽 5 的 sRGB 房间图集。Model.seeds 保存顶点蓝通道。
  夜景和模拟供电为全局预览开关，不读取实际供电或游戏时钟。房间灯光阈值按四等分近似。
  内嵌贴图使用 zlib 压缩，浏览器需要支持 DecompressionStream。
- 示例将几何和贴图嵌入本地 HTML，使用 WebGL2 实例绘制和正交视锥裁剪。请将含游戏资源的
  文件保留在本机。浏览器按系统语言选择简体中文或英文，支持拖动、缩放、俯视和斜视。
  使用首行配色和近似光照。单位记录数不等于建筑数。

### 建筑精细预览（native-render）

在 city_gpu 中用 `--refined` 替换 `--daylight`。沿用相同的相机、道路与静态城市快照。

```sh
cargo run --locked -p openscp-sdk --features native-render --example city_gpu -- --roads --refined --dolly shot.json dx12 CITY.egb MAP.package SimCityData frames --fxaa
```

宿主通过 `restoration::facade::inspection_with_interiors` 分别指定颜色、法线和房间贴图预算，
将得到的场景和 Atlas 传给 `CityPass::upload` 与 `set_daylight`。当 Atlas 包含法线或房间顶点数据时，
使用精细着色器。法线贴图按切线空间解码，窗洞按视线投影到房间图集，加入解析天空反射和高光。
预览按有电处理，未读取每栋建筑的供电状态。颜色数据使用首个调色板变体。
`normal_surfaces` 和 `room_surfaces` 只统计成功绑定的表面，是否能看见内景还取决于窗洞遮罩。

用 `LotLayer::read_refined` 加载后调用 `set_lots`，会绘制建筑和地面的投影贴花以及独立面片。
投影随静态几何生成。更换模型或位置后需重新加载。日志中 `missing_decals` 表示资源缺失，
`empty_projections` 表示未生成投影几何。招牌和涂鸦使用四色遮罩，特殊破洞和霓虹暂按静态纹理显示。
当前未实现动态霓虹、破洞专用视差和地块地面法线。

### 地形与建筑日间着色（native-render）

`restoration::facade::inspection` 生成配对的 Overview 和 Atlas。宿主上传 Overview 后，调用
`CityPass::set_daylight(&device, &queue, &atlas, sea_z)`。只需地形时可传空 Atlas。
水位单位为世界米，`native_render::terrain_sea_level` 优先匹配指定组，也接受只有一个地区描述的包。
示例找不到明确水位时会打印提示并采用 -870 米。调用 `TerrainMaterial::read` 读取地区描述、
地表立方贴图和 ED 土壤、树木、地下水数据，再用 `set_terrain_material` 绑定到日间渲染。
按 OpenSCP 地图预览的 0、2、4、5 面绘制泥土、植被、岩壁和沙地。缺少贴图时示例提示并保留程序化地形。
没有独立水面网格。

`LotLayer::read` 解析地块继承、遮罩、边框、底图和静态附属物，`set_lots` 独立于道路启用。
默认模式沿用 OpenSCP 的地块反照率合成。缺失遮罩会在 missing_masks 中计数并跳过地面。
附属物按存档资源槽选择，支持直接或包装记录里最多四级的模型表、单模型和树木。停放物体只反映存档时刻。
可用重复的 `--extra-package` 显式提供 EcoGame 脚本包，每个家族只使用一个版本。
普通模式、精细日照、`bindings`、跟随存档和 `save_view` 都会在同一安装的 `SimCityUserData/EcoGame` 直接子文件中
按存档版本补齐主脚本及扩展包。只读取属性资源。已提供的家族优先，以包内脚本 ID 和版本号匹配，
缺失或重名冲突时跳过该家族，在 `missing_scripts` 或 `ambiguous_scripts` 中报告。
SDK 宿主可用 `restoration::SnapshotScripts::for_install` 匹配安装目录，或用 `restoration::snapshot_scripts` 指定脚本目录，将返回的包追加到原有列表尾部。
跟随存档时用 `SavedCityFeed::poll_with_save` 获取同一份快照，每次从固定包列表重新匹配。
设置 `OPENSCP_SCENE_BINDINGS=1` 可让 `city_gpu` 和 `city_present` 将每个单元的绑定或失败原因写到标准错误。
`bindings` 的标准输出仍只抽取 128 条。完整检查见[存档模型解析](RENDERING.md#存档模型解析)。
Lot 使用快照位置，整场 update 后重新读取并绑定地块和地形，单独移动建筑实例不会移动地块。

日间建筑沿用 city_draw.html 的 building4 槽 0、1、4
和首个调色板变体，支持底层、覆盖层和透明裁切。未解析表面保留几何，拾取按原几何进行。
普通日间模式不启用建筑多级过滤、法线贴图或假内景。模型批次可能拆分为多个绘制区间，原批次数不等于 GPU 绘制次数。

相机或实例姿态改变无需重新上传材质。调用 CityPass::update 更换场景后须重新绑定对应的 Atlas。
日间着色与道路分别启用，默认关闭。下例复用下节的镜头格式，示例分配 384 MiB 的解码贴图预算。

```sh
cargo run --locked -p openscp-sdk --features native-render --example city_gpu -- --roads --daylight --shot shot.json dx12 CITY.egb MAP.package SimCityData frames --fxaa
```

### 离线城市镜头（native-render）

用同一份城市存档、匹配的 8192 m 地图和模型包生成静态场景。Dawn 等宿主可直接把
`native_render::PerspectiveCamera::matrix(aspect, near, far)` 的结果传给
`CityPass::set_camera`，每帧更新相机即可。存档只提供城市状态，缺失的资源不会自动补齐。
示例日志中的 `unresolved` 反映未解析项，`tallest center` 可用作取景参考。

将以下内容保存为 shot.json。每行依次为从零开始的帧号、相机位置、注视点、
垂直视场角（度）、滚转角（度）。位置采用场景的 Z 向上世界坐标，按实际城市调整。
帧号严格递增，每段在两端平滑起停，首尾帧都输出。单个第 0 帧可用于试拍。
视场角须在 0 到 180 度之间，视线不能垂直或长度为零。

```json
[
  [0, [-1200, -2200, 500], [400, 200, -700], 48, -3],
  [119, [0, -1250, -300], [550, 200, -690], 39, 0]
]
```

```sh
cargo run --locked -p openscp-sdk --features native-render --example city_gpu -- --roads --shot shot.json dx12 CITY.egb MAP.package SimCityData frames --fxaa
ffmpeg -framerate 24 -i frames/%06d.png -c:v libx264 -crf 16 -pix_fmt yuv420p city.mp4
```

把上面的 `--shot` 换成 `--dolly`，可用相同的关键帧沿弧线推进或拉远。
`PerspectiveCamera::dolly_to` 以注视点为中心，沿较短方向转动，按距离的对数插值，
让远景移动快、近景收得慢。每段使用五次曲线，起止速度与加速度均为零。
如需反向拉远，交换两个机位的参数并保持帧号递增。镜头不自动避障，需检查途经的建筑。

输出目录必须尚不存在。示例一次加载场景，逐帧生成 1920×1080 PNG，近远裁面为 1 和 50000。
视频编码由外部 FFmpeg 完成。镜头期间模拟时间冻结，现阶段只还原几何、部分贴图和道路，
天空使用纯色背景，没有游戏的水体、大气或完整光照。

### 原生几何后端（可选 native-render）

`native_render::CityPass::upload` 将 restoration::inspection 的地形、模型与实例矩阵上传一次。
宿主持有 wgpu 29 设备、队列和目标。在提交前用 set_camera 写入列主序世界到裁剪矩阵，
在单采样 RenderPass 内调用 draw，深度格式 Depth32Float，清除值 1。首版绘制全部批次，
只计算几何光照，未接入 WebGL 示例的材质、道路、模拟和实时游戏画面。

```sh
cargo run --locked -p openscp-sdk --features native-render --example city_gpu -- dx12 CITY.egb MAP.package SimCityData NEW.png
cargo run --locked -p openscp-sdk --features native-render --example city_gpu -- vulkan CITY.egb MAP.package SimCityData OTHER.png
```

示例要求硬件时间戳。1920×1080 离屏绘制预热 5 帧后统计 60 帧。
gpu_pass 只覆盖图形通道，submit_and_readback 包括编码、提交、等待和时间戳回读。
PNG 在采样结束后生成。两项都不能推算游戏 FPS。

### 日间写实预览

仅用于独立的 64 位渲染器。对同一组透视镜头分别导出原有精细模式和写实模式，
也可以在 Windows 独立窗口中漫游。输出目录必须尚不存在。两条后端都支持这些命令，
将 `vulkan` 换成 `dx12` 即可对照。

```sh
city_gpu --roads --refined --shot views.json vulkan CITY.egb MAP.package SimCityData original --fxaa
city_gpu --roads --cinematic --shot views.json vulkan CITY.egb MAP.package SimCityData cinematic --fxaa
city_present --inspect --cinematic views.json vulkan CITY.egb MAP.package SimCityData
```

`--cinematic` 也支持 `--dolly`。它需要完整的颜色通道，不能配合只测几何的
`--timings-only`。宿主用 `DaylightLook::Cinematic.scene_format()` 创建 CityPass 和
RGBA16Float 场景目标，再把同一模式传给 `Sunlight::bake_scene_with_look`。
体积遮蔽和短距离深度遮蔽取较强者，只调节环境光。远景沿用地区天气，晴天按
10 km 的距离尺度增加空气透视，散射颜色取自当前天空的地平线。按亮度压缩高光后
输出 RGBA8 sRGB，随后可选 FXAA。这里的浮点缓冲只用于内部计算，显示仍为 SDR。
现有 `bake_scene` 调用、游戏包及游戏内滤镜保持原样。

### 移轴摄影

独立渲染器的 `--tilt-shift` 与 `--cinematic` 二选一。建议从斜俯视的长焦镜头开始，
将希望看清的街区放在画面中央。镜头文件每个关键帧依次填写帧号、相机位置、
注视点、垂直视角和翻滚角。坐标使用城市的 Z 向上世界坐标，两种角度都用度。

```sh
city_gpu --roads --tilt-shift --shot views.json vulkan CITY.egb MAP.package SimCityData miniature --fxaa
city_present --inspect --tilt-shift views.json dx12 CITY.egb MAP.package SimCityData
```

渲染器从画面中心九个深度样本估算对焦距离，按像素位置和视空间深度计算
离焦半径。焦带保留全分辨率，焦外在半分辨率浮点颜色上采样圆形光圈，随后映射到
SDR 并按需执行 FXAA。切换镜头自动重新对焦，未做跨帧平滑。材质变化包括地面多尺度
混合、按树种模型识别的树冠受光、近岸透射与天空反射、屋面漫反射和玻璃掠射反射。

宿主使用 `DaylightLook::TiltShift`，先调用 `CityPass::upload_daylight` 选择材质，
上传各图层，再把相同模式交给 `Sunlight::bake_scene_with_look`。场景颜色使用
`look.scene_format()`，场景和深度使用相同尺寸、单层、完整分辨率的纹理视图。
输出为 RGBA8 sRGB，镜头处理在 `Sunlight::encode` 内完成，界面应在此后合成。
分辨率改变时重建目标和光照通道。离屏计时列不含镜头处理，不能由此推算完整帧耗时。

### 原生 Vulkan 与 48-EA 兼容路径归档

[原生 Vulkan 玻璃、主菜单参数与渲染目标](RENDERING.md)。新渲染工作只使用原生 Vulkan。下文记录已交付的 DXVK 包，供识别旧安装和回退。

旧入口为 `D:/real-ea/48-EA-DXVK/Start-48-EA.exe`。
此包使用 [48-EA 原配对](../../docs/re/traffic64-ea48-20261226.md)，保留 47 的行人修复、
48 的车辆批处理以及 EA 场景、界面和 8K 地形。启动前检查已安装的 DXVK、面板配置和后端选择。
同目录 `Audit-48-EA.exe` 查看交通审计，`Restore-47-EA.exe` 恢复 47 并保留 DXVK。

游戏继续提交 D3D9 命令，由 47 或 48 的 `d3d9.dll` 通过已有的
`OpenSCP-d3d9-backend.dll` 接口交给 x86 DXVK。两个版本都要保留各自的入口 DLL。
退出游戏后，安装目录中的 `DXVK-HUD-on.lnk` 和 `DXVK-HUD-off.lnk` 通过
[已有切换脚本](../../scripts/retail_dxvk_hud.py) 分别启用 DXVK 和恢复系统后端。
使用系统后端时从常规 48-EA 入口启动。

用户冷启动后检查本次的 `OpenSCP-map-runtime.status.json` 是否同时报告
`state=active` 和 `d3d9Backend=OpenSCP-d3d9-backend.dll`，再核对 DXVK 面板、
同城同镜头下的模型、路网、日夜材质和交通。保留相同的显示器组合和刷新率。
独立设备的呈现测试无法证明真实游戏帧率。DXVK 不会自动加载 SDK 的移轴或 DLSS。

后续原生渲染只以 Vulkan 为目标。实机接入需保留游戏实时场景、材质、深度和界面合成，
以游戏内结果验收。下面的存档查看器存在道路与模型还原缺口，只用于离线开发。

### Windows x64 原生 Vulkan 查看 8K 存档

用 `cargo build --locked -p openscp-sdk --features native-render --example city_present` 构建。
传入单个 EGB，或传入一座城市的目录以读取最近修改的 EGB。

```sh
city_present --vulkan-8k CITY.egb SimCityData
city_present --vulkan-8k --check-present CITY.egb SimCityData
city_present --vulkan-8k --taa --check-present CITY.egb SimCityData
city_present --vulkan-8k --export OUTPUT_DIR CITY.egb SimCityData
```

此入口只请求硬件 Vulkan，使用独立窗口，不启动 EA 游戏、不运行模拟或写回存档。
8K 指 8192 米地图，场景按 1920 × 1080 绘制。按存档的环境编号查找唯一匹配的
`03E421F0:环境编号:8238C400` 地形，缺失、冲突或未通过 1024 × 1024 高度网格校验时停止。
道路和建筑的还原缺口可从控制台的 `road_curves` 和 `unresolved_units` 检查。

按 1 查看清晰全图，2 或 R 回到移轴城区，3 切近景。WASD 移动，Q/E 升降，
右键拖动转向，滚轮前后移动，Shift 加速，Ctrl 慢速，Esc 退出。
`--check-present` 在隐藏窗口依次呈现三个视角后退出。`--export` 离屏写出
`1.png`、`2.png`、`3.png`，不会覆盖已有文件。两种验证都不衡量游戏帧率。

### 时域抗锯齿的输入

SimCity64 Portable v5.6.1 的 `Play_SimCity64_RTX.cmd` 第 98–106 行和
`bin/sc2013_hdr_dlss.cfg` 将 Vulkan、画面风格、DLAA 和帧生成分开选择。
本机配置为 cinematic、DLAA K、Reflex 2，HDR 与帧生成关闭。这些是配置值，
不能证明实际执行效果。EA x86 的 D3D9 转译路径与独立 SDK 的 Vulkan 设备各自管理资源。

独立宿主可在深度写完后使用 `native_render::CameraMotion::new(device, depth)`，
调用 `encode(queue, encoder, output, current, previous, [far, near])`。
示例镜头使用反向深度，普通深度则传 `[near, far]`。输入为未抖动的透视矩阵和对应深度。
输出与深度同尺寸，RG16Float，单位为像素，从当前像素指向上一帧，右和下为正。
首帧、切城、切镜和尺寸变化传 `None` 并让时域算法重置历史。天空只响应转动和变焦。
这一可选通道只覆盖静态几何，不会自动运行或启用 DLSS。

原生 Vulkan 宿主可用 [VulkanScene::encode_with_motion](RENDERING.md#相机和刚体运动向量) 同步处理移动的刚体，并通过 `temporal_inputs()` 取得同帧的颜色、深度、运动向量与相机矩阵。
可选的 [VulkanScene::encode_taa](RENDERING.md#原生时域抗锯齿) 在移轴景深前累积亚像素采样。示例使用 `--taa` 开启玻璃和时域抗锯齿，使用 `--glass` 单独开启玻璃。

后续接入顺序依照 [Streamline 设备指南](https://github.com/NVIDIA-RTX/Streamline/blob/main/docs/ProgrammingGuide.md)
与 [DLSS 集成指南](https://github.com/NVIDIA-RTX/Streamline/blob/main/docs/ProgrammingGuideDLSS.md)。

1. 在 x64 宿主创建设备前查询支持及所需扩展，安排 Vulkan 设备、队列、命令缓冲和图像状态交接。
   wgpu 视图不能直接作为 Streamline 原生图像资源传入。缺少支持时保留已有 FXAA。
2. 接入游戏端动态实例和连续身份，补齐透明特效处理。按同一帧标识提交
   无 UI 场景色、深度、运动矢量、输出目标、曝光及相机常量。统一矩阵布局和运动矢量比例。
3. 先在原生分辨率验证 DLAA 的静止细线、平移拖影和切镜重置，再按设备建议分辨率验证
   DLSS 超分。完成重建后再合成 UI。帧生成和显示 HDR 分别验收。

游戏基线使用独立脚本，对已打开的游戏 PID 运行
`python -B probes/runtime/retail_present.py PID NEW.csv --capture PATH/PresentMon.exe`。
需具备 ETW 采集权限。延时 5 秒后记录 20 秒，按交换链统计 Present 间隔，包含被丢弃帧。
省略 --capture 可以重新分析已有的 PresentMon v1 CSV。结果不代表显示器实际显示帧率。

### 显示路径和帧间隔

Windows 下用正在运行的游戏 PID 和十进制窗口句柄采集显示路径。示例只查询窗口和显示设备，
不启动游戏，也不需要 PresentMon 权限。每秒输出一行 JSON，采样次数允许 1 至 120。

```powershell
$game = Get-Process SimCity -ErrorAction Stop
cargo run --locked -p openscp-sdk --no-default-features --example display_trace -- $game.Id $game.MainWindowHandle 20
```

- paths 分别记录桌面分辨率、信号分辨率、刷新率分数和输出适配器。输出设备不能用来推断渲染 GPU。
- segment 在观察到显示路径、窗口所在屏幕、前台或最小化状态变化时递增。秒级采样可能漏掉短暂切换。
- window_hz 是窗口所在输出的配置刷新率，不代表游戏 FPS。镜像输出、窗口最小化或信息不足时返回 null。
- 原生宿主可在显示状态变化时更新 `display::Snapshot`，对每条交换链分别使用
  `display::FrameTracker::present` 传入同一单调时钟上的时间戳。只统计返回 Some 的间隔，
  按 Snapshot 分组，避免将焦点或显示路径切换前后的性能混算。示例自身不采集 Present。

### Windows 原生窗口呈现

`native_render::presentation::Presenter` 持有 wgpu Surface 和深度目标。用与窗口兼容的
适配器创建 Presenter，再按其 format 上传 CityPass。宿主在渲染线程调用 render，
传入客户区物理尺寸和最新 display::Snapshot。使用 FIFO，最大帧延迟提示为 2。
尺寸或输出路径变化后重新配置，最小化或零尺寸跳过绘制。超时和遮挡时宿主应退避。
收到 RecreateSurface 时先释放旧 Presenter，再通过原窗口创建新 Surface。格式变化时
重新上传场景。设备丢失需要宿主重建设备。

```powershell
cargo run --locked -p openscp-sdk --features native-render --example city_present -- dx12 CITY.egb MAP.package SimCityData 10
cargo run --locked -p openscp-sdk --features native-render --example city_present -- vulkan CITY.egb MAP.package SimCityData 5 --exercise
```

固定存档可在所有 `--extra-package FILE` 之后、图形后端之前加入 `--roads`，例如
`city_gpu --roads vulkan CITY.egb MAP.package SimCityData NEW.png --replay --fxaa`。
`city_present` 也支持该选项，不能与 `--follow` 或 `--sessions` 同用。
道路使用存档路径与资源包中的带状网格参数及纹理，参与深度测试，不写建筑拾取 ID。
日志单列覆盖曲线数、纹理数和三角形数，`missing_ribbons` 按路径类型列出没有可绘制带状网格的曲线数。
`curves_with_sweeps` 包含同时具有路面的路径，沿线模型按同一路径、同一类型的连续曲线摆放。
`road_geometry` 在路面带数量上加上只有沿线模型的曲线数（`model_only`）。沿线模型按实际生成的网格纵向范围计数，
已裁掉的组件不参与。同一曲线只计一次，局部覆盖不代表全段路面完整。`no_geometry` 按路径类型列出两者都没有的曲线。
支持的行道树按原有间距、尺寸和偏移实例化，精细模式使用与地块树木相同的树冠光照与透明度过滤。
`road_model_copies` 是实际生成的模型副本总数，`missing_models` 记录找不到模型或漫反射贴图的组件。
独立路口的材质仍未接入。使用 `city_gpu --roads --detail DETAIL.png vulkan CITY.egb MAP.package SimCityData NEW.png --verify-deltas`
可额外保存裁剪验证使用的俯视近景（未应用 FXAA）。两个输出文件都必须是新文件。
`RoadLayer::build` 只构建带状网格，`RoadLayer::with_models` 还需要传入 `inspection()` 生成的地形顶点。
SDK 调用方在成功更新整个场景后需要重新调用 `CityPass::set_roads`。

存档依赖的模型包若在 SimCityData 之外，可在 `city_present` 或 `city_gpu` 的首个参数前加
`--extra-package FILE`，例如 `city_present --extra-package SM1.package vulkan CITY.egb MAP.package SimCityData 120`。
可重复指定，先查 SimCityData，再按参数顺序查补充包。静态预览、bindings、逐帧输入和存档跟随使用同一顺序。
路径无效时停止加载，不会自动扫描归档目录或将文件安装到游戏。

在 Windows 的 `city_present` 窗口中，按住右键拖动平移，滚轮围绕画面中心缩放，Home 清除本地视角调整。
左键按上一帧的可见几何拾取，stderr 输出 tick、客户区像素和实例键，背景及地形返回 None。
拾取按需同步回读一个像素，测帧时避免点击。视口变化或上一帧未呈现时丢弃点击。
空格暂停或恢复预览的快照、流消费及插值。暂停期间仍能操作视角，计时继续，输入队列满时会阻塞写端。
本地平移和缩放叠加在宿主相机上，不回写存档或游戏。

在 city_present 或 city_gpu 命令末尾追加 `--fxaa`，启用空间抗锯齿。city_gpu 输出滤波后的 PNG，
计时只含原有几何路径。窗口缓存滤波前的场景颜色，每次展示仍执行全屏滤波。镜头、变换、
几何或窗口配置变化时重新绘制。窗口标题的 3D FPS 包括插值重绘，Present/s 统计提交次数。
汇总中 geometry 与 cached 之和等于 presented，motion_draws 是 geometry 中含插值写入的次数。
这些数字不能代替模拟频率、物理屏幕刷新率或不同画面的数量。

示例在独立窗口呈现静态几何 1 至 120 秒。可选 --exercise 需要至少 5 秒，依次缩放、
最小化和恢复测试窗口，检查三次状态变化。显示路径约每 500 ms 更新，短暂变化可能漏采。
标准错误输出存档标识、渲染设备及分段信息，标准输出是每次 Present 返回后的 CSV。
acquire_us、encode_submit_us 和 present_us 是 CPU 端调用耗时，不含重配置，也不代表
画面实际显示时刻。按段分析，排除每段首帧和 configure=true 的样本。窗口默认不抢焦点。
此示例不修改 SimCity 的渲染路径。

### 自动保存跟随（Windows 原生预览）

给 city_present 传入一个城市的存档目录，末尾加 --follow。目录只包含同一槽位的
state_file_<ticks>_<epoch-ms>.egb 快照。以日志中的 environment、tick 核对目标城市。
不要把多个城市的快照混放。

```powershell
cargo run --locked -p openscp-sdk --features native-render --example city_present -- vulkan SLOT_DIR MAP.package SimCityData 120 --follow
```

- `restoration::feed::SavedCityFeed` 按文件名中的保存时间和模拟 tick 选择最新快照，
  校验文件大小、修改时间、存档结构和文件名 tick。首个有效快照确定 game_id 和
  environment。不同身份或 tick 回退会被拒绝，主动回档后应重新启动跟随。
- 示例复用启动时打开的 package 集合，每秒在后台检查一次。文件未写完或重建失败时保留
  已显示的场景。完成重建后在渲染线程上传新网格，切换时更新 CSV 的 segment 和 tick。
  上传失败时继续绘制旧场景，等待下一份新快照。超出几何预算的单位仍计入 unresolved。
- 此模式只在游戏写出 EGB 后更新，不读取进程、不强制保存、不写回游戏目录。未同步
  两次保存之间的车辆、游戏镜头或模拟步骤。后台预览每帧主动等待 100 ms 以降低负载，
  跟随模式的帧间隔不应用作游戏帧率基准。--exercise 与 --follow 分开使用。

### 原生场景增量更新

- `CityPass::update` 在两次提交之间接收新的 Overview。以完整模型 TGI 和顶点、索引的
  SHA-256 校验复用条件。新增或内容变化的网格单独分配，移除的网格不再绘制。
  地形顶点数与索引不变时仅写变化的连续顶点区间。实例矩阵缓冲区容量不足时整体扩容。
  SDK 返回的 Changes 统计网格复用数（含地形）及几何、矩阵写入字节，不含相机和驱动开销。
  这条路径仍需在 CPU 端还原完整快照。city_present --follow 使用该接口。
- `CityPass::apply_frame` 接收同一城市回放通道的 Frame、宿主约定的统一 generation 和
  对应 Prepared 的 scales。单位键由 UID 和槽位组成。缺少的单位保留原姿态，未知单位、
  模型不符、代际不符、缺失缩放或非法矩阵会拒绝整帧。单位增删和模型变化使用 update。
  应用姿态不更新宿主的 CPU 包围盒。切换城市后重建通道及 CityPass。
- 同一设备和队列上先提交前一帧，再更新并提交下一帧。不得在录制与提交之间改写共享缓冲。
  在 city_gpu 命令末尾追加 --verify-deltas 可在计时完成后对含可见建筑的存档执行离屏验证。
  测试只在内存中移动实例、模拟错误网格和修改地形顶点，恢复后比对同一后端的像素。
  该测试不读取游戏进程，不代表游戏内实时数据采集或帧率提升。

### 跨城与丢包恢复（city_present 可选模式）

`city_present vulkan CITY.egb MAP.package SimCityData 60 --sessions scenes.json --smooth --replay`
从 stdin 接收带代次的增量流。原有 `--stream` 仍直接接收 SCP1，不能混用两种格式。
场景 0 使用命令行的初始路径及补充包。场景 1 起按本地 UTF-8 JSON 数组顺序编号，每行依次为
城市快照、地图包、数据目录及零个或多个补充包。相对路径从运行目录解析，输入流不能指定文件路径。

```json
[
  ["city-b.egb", "map-b.package", "SimCityData"],
  ["city-a.egb", "map-a.package", "SimCityData", "SM1.package"]
]
```

每帧为 ASCII SCG1、代次 u64 小端、场景编号 u32 小端、一个完整 SCP1 包。
初始代次和场景均为 0。每代序号从 0 开始逐一递增。旧代次及重复序号直接丢弃。
遇到序号跳跃、同代换场景或增量校验失败时，预览停止消费该代变换并冻结插值，继续呈现上次画面。
切城、模型或资源集变化及断流恢复均需发送更高代次的第 0 包，可重复选择同一场景。
发送方须先准备与新基准一致的完整快照，重新建立实例绑定，再发送相对该快照的增量。

窗口同步重读快照和包，重新上传几何并校验首包，成功后才替换场景、相机、拾取和插值状态。
切换期间可能短暂停顿。新快照失败需再次提高代次，不能退回旧代。截断或格式错误直接结束回放。
窗口退出时若仍在等待快照，进程返回失败。此模式只验证离线宿主回放，未接入游戏实时采集。

### 逐帧输入（SCP1）

在 city_present 的单个 CITY.egb 命令末尾加 `--stream`，通过二进制 stdin 发送数据。
与 --exercise、--follow 互斥。SDK 的 `native_render::stream::Packet::write` 可供宿主
直接使用，每帧发送完需 flush。独立窗口在 stderr 输出环境、基准 tick 和首个实例绑定示例，
stdout 仍为展示时间 CSV。SDK 不会自动从游戏采集数据。

可选 `--stream --smooth` 使用 `SmoothReceiver`，按相邻包到达间隔延后显示平移，最多 250 ms。
只处理序号和 tick 各加一、基底不变、位移不超过 32 个世界单位的变换。提前收到下个更新时先完成旧目标。
同 tick 的空包不会打断运动，镜头直接更新。停止输入后停在最后目标，不预测未来位置。
追加 `--replay` 可复用静止画面的绘制命令。切换场景时重建接收器。默认仍直接应用包。

宿主可在裁剪前用 `InstanceSource::from_snapshot` 将同步初始场景与图形模型表、实例槽位关联。
表键是图形属性的 `group << 32 | instance`，值为本次加载的模型索引，-1 表示缺失。
只接受图形键及变换唯一匹配的实例。重合实例需由宿主提供确定的绑定给 `InstanceSource::new`。
`InstanceSource::packet` 只发变更。宿主负责槽位复用时更新代次。同模型同绘制键的槽位可依次发送 `retire` 和 `recreate` 返回的包，
移除时将三角形缩成点，复用时立即显示新变换。换模型、换绘制键、切城或丢包时重建两端。
这组 API 接收已复制的字段，没有绑定游戏地址。city_gpu --verify-deltas 使用存档构造模拟模型表及槽位。

暂停时宿主可用相同 tick、更大序号和空 edits 发送新相机矩阵。按需调用 `CityPass::draw_pick`，
与颜色通道共用相机、视口和实例变换，使用独立的 R32Uint 和 Depth32Float 目标，分别清为 0 和 1。
可用单像素裁剪区。提交后将读取的编号交给该次返回的 `PickFrame::resolve`，0 对应地形或背景。
相机或实例变更会使旧结果失效。宿主调整视口时也应丢弃旧请求。拾取针对 FXAA 前的几何，不含 UI。

每个包按以下顺序紧密排列，数值使用小端。

- ASCII SCP1、环境 u32、初始存档 tick u64、严格递增序号 u64、当前模拟 tick u64、
  实例数量 u32（最多 8192）、相机标志 u8（0 或 1）。
- 标志为 1 时跟随一组列主序 16 个 f32，表示世界到裁剪空间的矩阵，深度范围 0 到 1。
  首次收到前自动适配窗口，之后由宿主负责宽高比。省略相机时保持上次视角。
- 每个实例包含 Overview 实例键 u64，模型 type、group、instance 各 u32，
  以及列主序 16 个 f32 的完整世界仿射矩阵（含缩放）。省略实例保留上次状态。

每次渲染循环最多消费一包，后台读取队列容量为一，写端可能阻塞，建议使用独立发送线程。
暂停时可重复模拟 tick。拒绝过期、场景不符、绑定错误或重复的更新包，序号只在成功后推进。
帧边界 EOF 保持最后状态，截断或未知格式终止。换场景、模型集合或表面格式需重新启动流。
相机与实例通过同一队列在两次提交之间写入，gpu_bytes 只统计此路径实际写入的字节。

### 正版城市位置采样（实验）

`city_present bindings CITY.egb MAP.package SimCityData` 不创建窗口。将 stdout 按 UTF-8
保存为 bindings.json，包含环境、初始 tick、按槽位排序的最多 128 个非零 UID 实例。
每行单位数据依次为完整 u64 键、入口 IID、模型 TGI 三个数、存档矩阵。不要经过浮点型
JSON 工具转存键。输出和采集文件放在项目 tmp 下的本次任务目录。

`python -B probes/runtime/retail_city_stream.py PID bindings.json NEW.scp --seconds 10`
要求已有正版进程且当前账号有只读访问权限。每次重启重新定位。默认独占创建文件，
追加 --pipe 时改用二进制 stdout，可用 subprocess.Popen 将其连接到同一 EGB 启动的
city_present --stream 的 stdin。日志走 stderr。文件回放每轮读取一个包，不复现原始时间间隔。
自动保存轮换后不得将旧绑定直接配给更新的 EGB。

探针复用 asset_watch 的槽位和版本戳检查。要求至少八处不同存档坐标在相同且唯一的
对齐偏移上与活动槽位、入口一致。此匹配是实验性推断，版本戳仅检查采样期间槽位复用，
不能证明它等于存档 UID。仅跟踪初始匹配中的最多 32 个位置，每次间隔至少 50 ms。
跨 tick 或向量变化时丢弃本次读取，绑定失效或模拟倒退时停止。外部读取不具备原子性。
保留存档旋转和缩放。日志 matched 的分母为输入绑定数，tracked 为实际跟踪数。
默认只采集已绑定实例的平移，静态建筑可连续产生零编辑包。

可选 `--graphics` 检查当前渲染器内的相机矩阵，只有视图与逆矩阵、透视投影及其组合一致且
复读稳定时才将变化的世界到裁剪矩阵写入 SCP1。每次运行重新定位，未找到时保留空相机。
同名 `.graphics.jsonl` 按序号记录相机位姿变化和临时交通槽位统计。图形数据与模拟 tick
并非原子快照。每次最多检查 128 条交通记录，重复槽位排除。位置差计数不能证明车辆身份，
不会把交通对象写到建筑槽位。开发版结构依据及限制见 probes/runtime/retail_graphics.py。
采样吞吐量与游戏呈现帧率分开记录。

### 交通交易观测（SCP-4）

`--graphics` 还会在模拟 tick 改变时读取独立的 `transport` 记录。按已注册的
`cartraffic` 和 `pedestriantraffic` 分别查找代理表，以表键关联共享交易。
`vehicles` 和 `pedestrians` 各自报告表内总数 total、有效样本数 sampled、位置变化次数 moved，
以及最多 64 条 points，顺序为交易槽、交通条目索引、XYZ 和速度向量 XYZ。
表头、桶或 tick 变化时拒绝对应样本，error 不能计作零流量。
相邻样本的槽、节点和条目一致、年龄未倒退且位移在 (0.01, 128] 时才计数。
节点和槽均可能复用。计数不代表不同车辆数，交通条目索引也不能直接当作模型标识。

依据包括 OpenSCP 的 traffic_tick_watch.py、2026-11-18 道路普查及开发版
SC/cTransportVehicle/UpdateAgentPosition.c 第 146–150 行和两个交通处理器的 GetAgent.c。
对照 [open-sc b29a8bf](https://github.com/alessandro-amos/open-sc/tree/b29a8bfbabbccfee0dea894801067de4fcf04a05)
的交通模块与本地 macOS 参考源码 SCGraphicsGame.cpp 第 18284、18430–18460 行，
UpdateTransports 会按批次调整绘制数组长度。不要用某一帧的绘制数组长度代替城市交通总数。
Windows 实测使用独立的 32 位布局，未套用 macOS 偏移。

2026-12-15 正版拉斯维加斯 60 秒只读采样，228 次交通读取中车辆有效 225 次、行人有效 223 次。
分别得到 9,881 和 14,272 个位置样本，记录 6,101 和 8,015 次位置变化。其余 3 和 5 次表变化均丢弃。
这项验证覆盖位置采集，尚未将这些交通对象绘制到独立窗口。

### 原生渲染视锥裁剪

CityPass 默认按当前世界到裁剪空间矩阵和实际网格包围盒裁剪建筑。每个模型只提交
首个至最后一个可能可见实例之间的连续区间，保留中间的不可见实例，以免增加绘制调用。
地形按原始索引顺序每 2048 个三角形计算一个包围盒，只提交首尾可见分块间的连续索引区间。地形完全在视野外时跳过绘制。地形高度或索引变化后重新计算包围盒。静止时缓存结果，相机、场景、回放姿态或 SCP1 实例矩阵变化后重新计算。
`draw_count()` 返回驻留批次数，`submission()` 返回实际提交的绘制次数、建筑实例数和含地形
的三角形数。可用 `set_culling(false)` 切换到全量绘制作对照。

`city_gpu --verify-deltas` 在原有验证中加入最高建筑附近 1280 × 720 世界单位的俯视镜头。
在同一后端对比三种模式的 1920 × 1080 颜色缓冲，轮流采集各 20 次 GPU pass 时间。模式 0 关闭全部裁剪，模式 1 仅裁剪建筑（调用 `set_terrain_culling(false)`），模式 2 同时裁剪建筑和地形（默认）。
此数值不包含 CPU 裁剪、模拟、交换链或显示等待，不能换算为游戏帧率。

### 正版游戏帧基线（已有 PresentMon 服务）

在游戏已运行且本机有兼容服务时，用 64 位 Python 调用签名可信、与服务构建匹配的
PresentMonAPI2.dll（API 3.3）。不随 SDK 分发 DLL，不启动新 ETW 会话。
参考 [Intel PresentMon v2.5.1 接口](https://github.com/GameTechDev/PresentMon/blob/v2.5.1/IntelPresentMon/PresentMonAPI2/PresentMonAPI.h)。

`python -B probes/runtime/retail_frames.py NEW.csv --pid PID --api PATH/PresentMonAPI2.dll --seconds 15`
使用默认服务。Intel Graphics Software 可按本机服务配置追加 `--pipe \\.\pipe\pm2_igs`。
输出放在项目 tmp 的任务目录，重复分析已有 CSV 时省略所有选项。会话返回 20 表示客户端与服务不匹配。
每次测试前后用 display_trace 记录窗口输出，避免在测试期间切屏或改变焦点。

按 PID、交换链和 QPC 频率分组。interval_fps 来自 CPU 帧起始间隔，displayed_fps 为有效正显示时长
均值的倒数，p95_ms 和 over_50ms 来自起始间隔。timing_mismatches 统计与该帧 CPU 时长相差超过
0.1 ms 的间隔。核对有效区间 span_s 和样本数，启动延迟与服务批量投递可能缩短覆盖时间。
foreground_at_poll 仅表示读取批次时的焦点。此工具无法识别城市、镜头或模拟速度，需独立记录。

## Save visualization and regional SCMOD export (0.3.11)

Enable `save-visualization` and/or `save-share` independently. Neither needs
a running game or a GPU. Examples from the workspace root follow.

```sh
cargo run -p openscp-sdk --features save-visualization --example save_view -- CITY.egb MAP.package SimCityData overview.png detail.png
cargo run -p openscp-sdk --features save-share --example share_region -- REGION_DIRECTORY NEW.scmod
```

Pass a validated `save::Save`, the matching environment's terrain package and
ordered source packages to `save_visualization::Scene::read`. The last two
arguments bound distinct model geometry and decoded color, normal and interior
textures in bytes (use `[0; 3]` for geometry only). Use `scene.png(scene.overview(1536))`
for a full map. Set camera center in metres, horizontal span, yaw and tilt in radians,
layer visibility and output dimensions (1–4096 each) for detail views.
The PNG uses shaded relief, path centerlines and projected mesh triangles with
cartographic colors. The camera uses positive Y up at zero rotation. Hosts can
use `geometry`, `atlas`, saved unit keys and `geometry.unresolved` for interactive
views. For a static CityBox plan, use `scene.snapshot_png(1024)?` with texture
budgets set to `[0; 3]`. It draws shaded terrain, flat projected building
silhouettes and path centerlines. Missing assets stay unresolved. Preview rendering does not simulate
traffic, power or game lighting. The original 512-pixel resource API is unchanged.

For a closed region returned by `save_context::Context::scan`, call `region.share()?`
to recheck the selection and capture its family. Standalone hosts can use
`save::share::RegionArchive::read`. Inspect metadata for personal information before
sharing. Supply a stable unique mod ID, version, name and game requirements to
`write`. The example uses a sample identity for local testing. Recipients need
the matching map and mods. A capability check alone cannot verify a running game.

## 声明式物料生成与体积试验（SCP-71）

开启 `distribution` 和 `package` 后，宿主先按 Mod 核验能力，用
`MaterialCatalog::verify` 完整验证归档，再把可信编译器、已解码的基础资源和字节预算交给
`distribution::StaticPackageCache::generate`。返回值是可暂存的静态 DBPF 字节。
混有原生部署文件的归档需要另行组合，不能只安装生成部分。宿主仍须在激活前执行存档预检。

缓存只保留上次成功结果。归档摘要覆盖配方版本、参数、输入顺序及文件声明。
缓存还区分依赖版本与编译器标识。宿主必须将会影响输出的游戏构建、提供者和配置纳入编译器标识。
命中时仍验证输入摘要。字节预算约束声明的输入和最终输出总量，宿主负责约束回调的工作内存。

### 本机离线样本

| 样本 | 完整 SCMOD 字节 | 声明式 SCMOD 字节 | 额外首次下载字节 | 两种方式的 DBPF 字节 | 冷生成 / 缓存命中 |
| --- | ---: | ---: | ---: | ---: | ---: |
| 建筑资源子集 | 269928 | 79056 | 0 | 825557 | 1.879 / 1.040 ms |
| 地形资源子集 | 62552 | 21673 | 0 | 262484 | 0.620 / 0.372 ms |
| 合成单属性 | 837 | 507 | 0 | 148 | 0.075 / 0.015 ms |

测试使用已安装的基础资源和内置样例回调，无需网络下载。计时为一次本机运行，含输入核验，
不含首次读取游戏文件、打开归档及写盘。安装字节仅计最终 DBPF，不含下载缓存。
建筑和地图各选取四条原版资源，第一条作为作者文件，另三条由本机提供。
建筑样本另携带和平饭店的图形引用和行为规则 PROP（源包 SHA-256
`87a9a8b67156bcc43b5349b7c37be230a6adc0bacb016cf713ec12ddaa3ec5ac`）。
合成属性通过 `resource::compose_resource` 将 100 加到 110，对照独立写入 110。
所有样本均在内存中对比 SHA-256 和完整 DBPF 字节，回读验证 TGI 顺序及每条资源的解码数据。
这些子集用于验证资源重建，不能证明完整建筑、地图或游戏行为已验收。

运行 `cargo test -p openscp-sdk --features distribution --test material_generation -- --nocapture`。
设 `OPENSCP_GAME_DATA` 指向含 SimCity_Graphics.package 和 SimCity_RegionTerrain0.package 的目录，
设 `OPENSCP_BENCH_BUILDING` 指向上述建筑包以包含图形及行为字段。未提供本机文件时只验证合成样本。
