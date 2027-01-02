# Native SDK 声明式能力 API v1

**可独立选择寻路、连续日照、水面、玻璃反射、连片云层和建筑立面画质。** EA V2 适配器从 100-EA 起支持水面和玻璃，101-EA 新增连片云层。104-EA 新增立面档位，实机验收待完成。旧适配器只登记已验证的能力。Dawn 设置页、跨语言命令行和其余能力仍在规划中。

## 当前接入方式

SDK 0.4.0 的优化已经过用户实测确认。下文的独立适配器回放用于验证组合和失败回退，性能表现随城市和硬件而异。可直接使用 [六项能力请求示例](available.json)，删掉不需要的键即可。可用项以目标的 `planner.catalog_json()` 为准。旧 `example.json` 含用于测试兼容回退的设计项。

[水面和玻璃示例](water-glass.json) 只要求启用水面，玻璃可选。能力都在下次启动时生效。

| 能力 ID | 参数 | 效果 |
| --- | --- | --- |
| `traffic.pathfinding` | 无 | 寻路加速 |
| `render.sun-motion` | 无 | 连续日照与投影 |
| `render.water` | `options.swellPercent` 为 0 至 150 的整数，默认 100 | 随机化水面细纹、反射与移动的宽波。0 仅关闭宽波，省略整个能力才保留原版水面 |
| `render.glass` | 无 | 独立开启玻璃反射 |
| `render.facade` | `options.tier` 为 1 到 3 的整数，默认 2 | 建筑表面明暗、法线、玻璃环境反射与自适应浮雕 |
| `weather.clouds` | 无 | 在城市大气合成时增加带日照明暗的双层云带，保留近景深度遮挡 |

只请求最高档建筑立面可用以下配置。

```json
{"format":"openscp.native/1","capabilities":{"render.facade":{"major":1,"options":{"tier":3}}}}
```

省略 `render.facade` 即关闭，V2 不接受 0。轻量档 1 保留原始浮雕步进，均衡档 2 增加墙面高光保护和自适应浮雕（最多 49 次步进采样、3 次二分），最高档 3 使用 103 的完整预算（97 次、4 次）并调整玻璃遮罩内的反射对比度。步进上限不含覆盖检查，实际会提前退出。只有游戏选中的匹配材质生效。这里使用游戏已有的环境贴图，不增加邻楼投影或整屏反射通道。独立的 `render.glass` 仍只选中原来的玻璃材质。

普通 `Start-104-EA.exe` 无参数预选 3，`--quality=0` 可对照 102 的立面路径，`--quality=1` 到 `--quality=3` 按本次启动选档。V2 显式配置不继承这个预选值，旧适配器不应登记 `render.facade`。

105-EA 只扩展最高档。在匹配的 T2/T3 反射立面上，两个尺度的表面细节随贴图坐标移动，并随像素覆盖范围变大而淡出。原有法线决定边缘明暗，窗洞深度参与凹槽着色。玻璃沿用 s6 环境贴图和原有的透明度遮罩，按视角和窗洞高度调整反射，保留室内亮部。没有实时邻楼重绘。其他档位沿用 104 的行为。

使用普通 `Start-105-EA.exe` 进入城市，最高档下按住 Ctrl+F6 查看同一浮雕下的 104 材质，松开回到 105。只对匹配的反射材质有效，地址空间紧张时可能跳过对照。这个按键不属于 V2 配置协议。Ctrl+F8 仍然只分屏比较后处理。

106-EA 的普通启动器默认最高档。进入城市后按住 Ctrl+F6 查看 105，松开恢复 106。档位 0、1、2 和 V2 的按需启用规则不变。最高档的 16 种反射立面沿用 105 的浮雕采样、窗墙遮罩和内景。日照强时提高直射光暖色分量，天空漫反射偏冷，日照减弱时收敛。两者均在叠加局部灯光前处理。墙面颗粒与纵向水痕共用模型纹理坐标，原覆盖层保护窗框。玻璃遮罩内扰动环境贴图采样方向，并用残留水痕改变反射色和强度。水痕为静态材质细节，不模拟实时雨滴或屏外邻楼。

离线对照使用同一台设备和相同场景输入。16 对程序均检查浮雕循环字节、按键往返及缓存释放。两版最长程序的材质阶段均为 1798 个 DWORD，浮雕合成后均为 1978 个，未提高原来的长度限制。8 栋原版建筑的局部和整栋视图使用固定光照和测试环境贴图，105 的参照帧与窗墙遮罩分别和上次离线结果逐字节相同。实际日夜、移动镜头和 8K 城市帧率仍需实机确认。

单独请求云层的最小配置如下。

```json
{"format":"openscp.native/1","capabilities":{"weather.clouds":{"major":1}}}
```

V2 的 `weather.clouds` 使用独立的匀速漂移和原版太阳输入。它不要求连续日照，不加载天气工作线程，不修改原版粒子集合，也不会启用晨雾、雷暴、工业烟雾或水面。使用普通 101-EA 启动器时，云层随已有城市风场移动，降雨时增加云量，并调整原版五个云片发射器。详见[云层渲染与验证](clouds.md)。

宽波改变水面着色，不修改地形、水位或岸线。普通 100-EA 启动入口沿用整包策略，宽波取 100。使用 V2 时，未声明的能力保持关闭。相同的默认值和显式 100 合并，越界、小数或未知参数会产生问题报告。

第三方 Rust 消费者同时启用 `openscp-sdk` 的 `launch` 和 `extensions` feature。无需默认 feature。只做 JSON 解析可以单独启用 `extensions`。下例的 `bytes` 来自使用者，目标和授权必须由宿主独立提供。

```rust
use openscp_sdk::{extensions::NativeProfile, launch::*};

fn plan<'a>(
    planner: &'a NativePlanner,
    intent: LaunchIntent,
    observed: RuntimeEvidence,
    context: LaunchContext,
    bytes: &[u8],
) -> Result<PreparedLaunch<'a>, Box<dyn std::error::Error>> {
    let request = NativeProfile::parse(bytes)?;
    let preview = planner.preview(&[("player", &request)]);
    // Display the preview and issues before confirming this combination.
    Ok(planner.prepare(intent, context.route(true), observed, &preview)?)
}
```

调用方先用已验证的 `RuntimeFacts` 创建 `NativePlanner::new(verified)`。目标证据须包含 Windows x86 的 `NATIVE_BUILD`、接口 `NATIVE_INTERFACE` 版本 2、同名库条目 `NATIVE_ADAPTER`，以及由 `set_adapter_revision(id, NATIVE_ADAPTER)` 登记的实际提供项。只有宿主核验对应构建和组件后才能记录这些证据。常量、用户提供的配置和当前进程自报均不能单独证明适配器可信。

- `planner.catalog_json()` 列出目标已登记能力、双语名称和参数约束。宿主按已获授权的具体 ID 调用 `planner.grant("player", id)`。默认没有授权，`planner.deny(id)` 否决所有来源的对应请求。
- `preview.ready()`、`selected()` 和 `issues()` 支持无副作用检查。调用方确认后才能准备，并在确认启动时消费 `prepared.spawn()`。只允许隔离的新子进程，包括零增强方案。返回的 `LaunchedSession::native_report(None)` 对已选项报告 `Unknown`。若宿主已有可信回执，可传入 `Some((&receipt, &observed_process))` 验证。SDK 不为此增加游戏内探测。
- V2 子进程显式传递空计划，跳过旧版预读、交通预设、图形增强和外部工作进程。未走 V2 的旧启动入口保持原来的启动策略。请用下面的独立测试验证组合。
- 独立寻路复用原有方向查询、费用松弛、队列和路网重分配处理，不开启交通策略、目的地替换、通勤或 Traffic64。连续日照只改变太阳时间输入。玩家或环境否决、会话冲突和目标变化在启动前阻断。原生端准备期间若有必需项无法匹配则撤回全部可选增强，保留必要地图支持，不重启游戏。

| `capabilities` 中的键 | 普通城市准备项数 | 自定义地图准备项数 |
| --- | ---: | ---: |
| 空对象 | 0 | 21 |
| `traffic.pathfinding` | 17 | 36 |
| `render.sun-motion` | 1 | 22 |
| 两者 | 18 | 37 |

水面、玻璃和建筑立面按匹配的着色器分别生效，均不增加表中的准备项。启用云层时复用城市生命周期入口。普通城市在未启用寻路时增加 2 项，其他情况不增加。六个开关共 64 种配置，普通城市和自定义地图分别检查。自定义地图的 21 项中已包含两个城市生命周期入口，普通城市单独启用寻路时需要这两个入口。测试同时校验 15 项寻路处理的实际目标、合成路网行为、全天太阳计算以及失败回退。准备项数量不能证明游戏内命中或性能改善。

运行 [消费者与原生组合测试](../tests/native_profile.rs) 时，在项目专用临时目录下设置 `TMP`、`TEMP` 和 `CARGO_TARGET_DIR`。将 `OPENSCP_NATIVE_TEST_ADAPTER` 指向本分支生成的独立 x86 `sdk-test.exe`，`OPENSCP_NATIVE_TEST_ROOT` 指向包含测试地图的 EA 根目录，`OPENSCP_NATIVE_TEST_IMAGE` 指向离线 EA 镜像。适配器以只读数据方式解析游戏文件，不启动游戏。

```text
cargo test --locked -p openscp-sdk --no-default-features --features extensions,launch --test native_profile -- --include-ignored
```

## 完整设计与后续迁移

设计基线为 `dev/native-sdk@76612148`（Dawn 96-EA）。以下描述完整目标，以本页当前接入范围为准。示例目录只能用于设计验证。


## 一份选择，三类使用者

玩家只勾选寻路、连续日照和动态雨雾时，辅助驾驶、换道、雷暴、建筑遮蔽调整都保持原版。第三方启动器提交相同的选择，应得到相同的能力集合。Mod 可以声明需要什么，最终由宿主按玩家授权决定。

- 对外契约是带版本的 UTF-8 JSON。Rust 提供类型化入口，其他语言可以生成同一份文档交给宿主。无需 Dawn、GPU 或运行游戏即可解析及预览。v1 不要求常驻服务或特定 UI。
- 以**一次启动**为单位。一个安装可以保存多套方案，运行库只读本次已确认的结果。升级不会让旧方案自动包含新功能。
- 编译时 feature 决定发行物具备哪些实现。宿主授权和本次声明决定实际使用哪些实现。默认 feature 及现有 Rust 导入路径保持原样。
- 本约定覆盖所有会改变启动、加载、模拟、画面、资源使用或工具行为的可选增强。独立的读包、编辑、离线渲染等库函数仍由调用方按需调用。安装、身份、存档兼容和完整性检查始终生效。

## 1. 第三方最小请求

只要寻路时提交以下文档。

```json
{
  "format": "openscp.native/1",
  "capabilities": {
    "traffic.pathfinding": { "major": 1 }
  }
}
```

[组合示例](example.json) 把寻路设为必需，同时选用连续日照、40% 的建筑遮蔽和动态雨雾。另有 [请求结构定义](profile-v1.schema.json) 和 [四项示例目录](example-catalog.json)。

| 字段 | 语义 |
| --- | --- |
| `format` | 文档版本。遇到不支持的版本时拒绝整份输入，保留原文件供升级。 |
| `capabilities` | 按稳定 ID 索引，出现即请求。空对象表示该来源不请求增强。不支持通配符、按前缀全开或跟随最新版全开。 |
| `major` | 精确能力主版本，映射到现有 `minMajor = maxMajor`。与 SDK 版本、适配器版本、EA 包号分别协商。 |
| `required` | 缺省为 `false`。可选项不可用时保留原因并跳过。必需项不可用时本次请求不能执行，不获得额外权限。 |
| `options` | 缺省为 `{}`。只接受该 ID 和主版本声明的字段、单位、类型和范围。省略值由目录明确补齐，显示在预览里。 |

解析前限制单份输入为 64 KiB、嵌套深度 8。每层拒绝重复键，拒绝未知结构字段和非有限数值。结构错误拒绝文档。未知 ID、主版本不支持或能力参数错误按该项 `required` 处理并给出字段路径。参数的类型和范围来自目录，不允许隐式截断、拼接命令或解释任意表达式。

请求不得携带 `owner`、授权、二进制路径、环境变量、入口地址或执行代码。宿主从已验证的来源提供请求者身份、安装和作用域。导入方案只进入预览，保存或应用由玩家决定。第三方只需提交希望使用的能力，无需枚举其他项目的关闭值。

**关闭与零值有不同含义。** 省略 `render.building-occlusion` 恢复该层的原版处理。选中并设 `strength: 0` 表示主动移除这项遮蔽，`0.4` 表示目标单层强度。EA95/96 的 0.4 目前是源码常量，独立调节和零值须等待适配器支持。

## 2. 对外调用与职责

沿用 [SDK 架构](../ARCHITECTURE.md) 的 `extensions` 和 `launch`。下表为拟定接口，方法名可在首个实现评审时定稿。对外以 `launch::NativePlanner` 作为完整入口，清单工具可以只依赖 `extensions`。

| 操作 | 输入 → 输出 | 责任 |
| --- | --- | --- |
| `extensions::NativeProfile::parse` | JSON → 请求或字段错误 | 纯解析。第三方无需导入游戏运行库。 |
| `planner.catalog(target)` | 目标与宿主登记表 → 能力目录 | 列出可用、不可用及原因。发现能力不启动服务。 |
| `planner.preview(requests, policy, target)` | 已归属请求、玩家策略、目标快照 → `Preview` | 无副作用地求解组合，列出变更、参数、依赖、冲突、拒绝原因和需要重启的项。 |
| `planner.prepare(intent, preview, evidence)` | 原始启动意图、已确认预览和当前证据 → `PreparedLaunch` 或错误 | 复核目标、授权及必要组件。目标或组合改变则返回差异，要求重新预览。 |
| `prepared.spawn()` | 消耗一次性计划 → `LaunchedSession` 或错误 | 仅宿主可调用一次。保留原参数、身份校验、EA 启动保护和并发限制。 |
| `session.report(evidence)` | 已有的会话证据 → `NativeReport` | 区分选中、已接受、实际命中、回退及未知。没有证据时不宣称生效。 |

非 Rust 启动器也以 JSON 交换请求、目录、预览和报告。持久化只保存玩家请求与授权，不保存可执行计划。宿主可提供自己的文件导入或语言绑定，绑定必须复用相同解析与求解规则。裸 JSON 不授予启动能力。

跨语言绑定以 `catalog`、`preview`、`report` 为只读操作。建议随现有宿主提供标准输入输出形式，例如 `native preview --json` 从标准输入接收一份请求，标准输出只返回一份版本化 JSON，诊断写入标准错误。退出码 0 表示计划可执行，2 表示输入错误，3 表示组合被阻断。启动仍走宿主原有入口，不能把预览结果当成执行命令。

### 复用现有实现

1. `openscp-extension` 负责数据类型、目录校验和选项合并。保留 `CapabilityRequest`、`CapabilityProvider`、`resolve_capabilities` 的版本、授权、依赖、冲突及作用域语义。不要向已有的公开结构体增加必填字段。
2. 相同 ID、主版本、实现和规范化参数的共享设置合为一次宿主请求，原始请求者单独记录。请求者各自授权后才能参与合并。内部由宿主唯一持有实际开关。保留既有 `Event / Transform / Exclusive` 扩展派发语义，不把普通开关伪装成事件，也不合并真正互斥的写入者。
3. `sc-launch` 通过可选依赖消费 `openscp-extension` 的结果。由 `openscp-sdk` 组合启用 `launch` 和 `extensions`，保持仅启用任一项的旧消费者可编译。沿用 `LaunchIntent`、`RuntimeEvidence`、`CapabilityOffer`、`SessionPlan` 和既有构建、接口及适配器修订校验。只把已选项送入协商，不能把整个目录作为候选全部启用。
4. 新的严格启动路径在准备与创建进程之前各核对一次必需集合。现有 `SessionPlan::prepare/spawn` 允许在失败时清空增强并继续启动，不能直接当作严格执行入口。复用底层校验，增加可返回阻断结果的内部步骤，旧调用语义保持不变。Dawn 原有 EA 保护和启动观察只执行一次。

### 目录条目

对外稳定键为 `(id, major)`，沿用 `extensions` 的小写分段名称规则。目录由宿主可信实现生成。示例目录的 `kind: design-fixture` 仅展示与请求校验相关的字段，不能作为生产授权来源。

| 信息 | 必备内容 |
| --- | --- |
| 选择和显示 | ID、主版本、分组、简中和英文名称与说明、影响类型、生效时机、参数 Schema、单位、默认值和范围。 |
| 组合 | `requires` 和 `conflicts` 表示玩家可见的能力关系，依赖项含 ID 和主版本。内部共享服务、资源写入范围及互斥实现由适配器私有描述。 |
| 可用性 | 当前构建、后端、设备与画质约束，是否可独立开关，支持的选项和组合，来源版本、拒绝码及验证等级。 |
| 执行约束 | 回退方式，是否改变模拟结果、存档要求或联机一致性。执行适配器、授权和准确的构建证据只由宿主提供。 |

## 3. 组合规则

1. **默认零增强。** 每份声明仅代表该来源。玩家自己的已确认选择直接参与，第三方仅在获准的安装、来源、能力、主版本和参数范围内参与。关闭某项会设置玩家级否决，覆盖 Mod 和预设。界面允许撤销否决。“全部关闭”使用会话级否决，覆盖所有来源。只要存在未满足的必需项就要先解决冲突。拒绝某个 Mod 的请求不阻止其他已授权来源独立使用。
2. **兼容与安全优先。** 先过滤不支持的构建、授权、强制禁用和已知不兼容项。紧急旁路的优先级高于一切启用请求。组件授权与实际可运行性分别判断。
3. **依赖透明。** 玩家可见的前置能力必须单独选中。预览可提出“一并启用”，确认后把每项显式写入方案。依赖缺失、失败或成环只沿依赖关系传播。纯内部服务可按需共享，最后一个使用者退出计划后不再创建。服务不能隐含新玩法、画质变化或未披露的进程。
4. **冲突确定。** 相同参数去重。玩家直接选择优先于第三方建议，不能满足的第三方必需项仍然阻断原请求。相同优先级下，已批准的必需集合及其依赖优先，两项必需冲突则阻断，两个可选项冲突则都跳过并给出选择。不同主版本和不同规范化参数也按冲突处理，不按文件顺序覆盖。
5. **最终复核。** 排除冲突后重算依赖，裁掉孤立的内部服务。按 ID 固定输出顺序。任一必需项失败时 `ready=false`、可执行集合为空，仍保留逐项诊断。宿主可让玩家另选方案或明确移除有问题的请求后重新预览。
6. **绑定预览。** 计划包含授权范围、实现版本、最终值、依赖、目标构建、后端及有序内容标识。对规范化结果生成确定性指纹。原始字节摘要仅用于识别变化，不代替权限校验。客户端不得自行编辑预览后直接启动。

例如，玩家选择寻路和雨雾，同时明确禁用雷暴。某天气 Mod 可选请求雷暴。以下为精简的预览响应，`source` 由宿主填写。

```json
{
  "format": "openscp.native.preview/1",
  "ready": true,
  "selected": {
    "traffic.pathfinding": { "major": 1, "options": {} },
    "weather.rain-fog": { "major": 1, "options": {} }
  },
  "issues": [
    {
      "source": "example.weather",
      "id": "weather.thunderstorm",
      "code": "player_denied",
      "required": false
    }
  ],
  "apply": "nextLaunch"
}
```

若该 Mod 将雷暴声明为必需，返回 `ready=false`，`selected={}`。玩家可保留自己的设置并在本次组合中排除该 Mod 后重新预览。不得静默启用雷暴或卸载 Mod。

## 4. 现有优化如何归类

以下是**迁移目标**。除已有的 `city.load.burst` 外，表内名称是建议 ID。每一行可包含多个独立选项。实际支持程度由随构建发布的目录决定，未完成隔离验证时返回 `not_independent`。既有功能先登记，再拆分，不能据此表声称 EA96 已经支持分项切换。

| 玩家可选的能力 ID | 现有实现与拆分要求 |
| --- | --- |
| `traffic.pathfinding`、`traffic.destination-search`、`traffic.road-refresh` | `sdk_route.h`、`sdk_frontier.h`、`sdk_relax.h`、`sdk_destinations.h`、`sdk_road_edit.h`。寻路加速与目的地选择、道路修改刷新分开。加速项要验证原有路线、费用和同分处理。 |
| `traffic.lane-balance`、`traffic.assisted-driving`、`traffic.pedestrian-commute` | 车道均衡、辅助行驶、行人通勤分别登记。会影响决策的项标注模拟影响。Traffic64 是实现细节，不能因工作进程存在就附带启用整套交通策略。 |
| `render.vehicle-motion`、`render.pedestrian-motion` | 由交通姿态、帧更新和步态路径拆出，纯表现能力不能改变移动决策或模拟位置。 |
| `simulation.rules`、`simulation.agents` | `sdk_sim_rules.h`、`sdk_simulation.h`、`sdk_agents.h`。规则时钟、批处理和工作线程按等价性归属，禁止切换后重排游戏逻辑或污染存档。 |
| `city.load.burst`、`load.read-ahead`、`load.decompression`、`load.parcels`、`load.mesh-cache` | 保留已有加载 ID。区分宿主预读、游戏内资源解压、地块处理和缓存。加载提速不得修改任何天气或材质。 |
| `memory.city-gc`、`memory.heap-growth`、`memory.texture-cache` | 城市回收、堆增长和贴图缓存分项。保障所选功能正确性的资源上限、设备恢复和一致性校验随实现保留。 |
| `render.backend`、`render.hdr`、`render.frame-pacing` | 后端属于单选配置。HDR 依赖实际设备和可用后端。Skyline、画质档位和共享纹理能力作为适配器条件，不能因此自动替换用户已有图形层。 |
| `render.draw-cache`、`render.terrain-lod`、`render.particles`、`render.ui-composition` | 绘制复用、地形可见性、粒子批处理和界面合成分别控制。地图尺寸要求的正确性修复不归入可关闭的画质策略。 |
| `render.sun-motion`、`render.shadow-cache`、`render.building-occlusion`、`render.contact-shadows` | `sdk_sun.h`、`sdk_city_draw.h` 和建筑材质分开。连续日照不强开天气或阴影缓存。关闭缓存时仍应采用正确太阳方向。 |
| `render.lighting`、`render.glass`、`render.water`、`render.bloom`、`render.depth-of-field` | 按可见效果拆分材质和后处理。共用同一着色器时一次生成所选组合，保留玻璃、内景、夜灯、HUD 和未选效果。 |
| `nature.grass`、`nature.trees`、`nature.wind` | 草木外观和随风摆动分别选取。读取风向的内部服务不等于启用树木摆动。 |
| `weather.rain`、`weather.overcast`、`weather.rain-fog`、`weather.morning-fog`、`weather.wet-roads`、`weather.thunderstorm` | 原生降雨状态可共享。只开湿路时沿用原版雨滴、云和闪电。晨雾可独立使用时间输入，雷暴不得将无雨天变为暴雨。 |
| `weather.clouds`、`weather.cloud-lighting`、`effects.smoke` | 云量、云层光照和工业烟雾分开。`sdk_rain.h` 当前同一路径会处理多种效果，须在解码后按计划分项，原始资源只验证一次。 |
| `camera.visibility`、`capture.screenshot`、`capture.video`、`capture.audio` | 镜头遮挡、截图、录像和音频分别授权。选用能力仅开放相应操作，发起录制仍需明确用户动作。 |
| 地图兼容要求 | 涉及可选增强时注册具体 ID。自定义地图必需的尺寸、地形采样和兼容约束作为内容要求单列。缺失时说明无法加载该内容，绝不以错误尺寸继续加载。 |

**迁移必须覆盖所有实现。** 从 `runtime.cpp`、`sdk_entries.h`、`proxy.cpp`、`sdk_draw.h`、Rust 材质分派、桥接层、外部工作进程和启动器逐项建立对应表。每个会改变行为的分支都要归为一个或多个能力、只为已选能力服务的内部设施、带依据的必要兼容逻辑，或冻结的旧版路径。发布检查拒绝未归属的默认开启项。共享设施在预览中披露额外进程及资源影响。

## 5. 运行边界和兼容

### 避免旧版默认开启

EA96 的 `Launch49.cs::SelectTraffic` 在未指定值时会为子进程开启交通优化。`sdk_traffic_mode.h` 区分缺省、显式关闭和辅助模式。`sdk_entries.h` 会在 EA 目标准备连续日照，`sdk_rain.h::atmosphere` 同时处理闪电、云、烟和雨。只在启动器增加布尔开关无法保证选择生效。

| 入口 | 约束 |
| --- | --- |
| 老宿主配老运行库 | 保留已有 `with_traffic_optimizations`、INI、环境变量和旧路径。不能标注为支持任意组合。 |
| 新宿主配老运行库 | 仅展示可证明可控的旧版整组，列出实际包含项。无法精确表达请求时返回 `not_independent`。不能保证零增强时明确阻断这条路径，提供已验证的普通入口。 |
| 新运行库的声明式入口 | 缺省为零增强，空方案显式传空。旧开关只能否决或进一步约束本次授权。旧环境、缓存和上次方案不能补开未选能力。 |
| 显式保留旧体验 | 将用户确认的已知版本展开为固定 ID、版本和参数的快照。尚不可拆分时保留独立旧入口，不把新版能力追加进旧预设。 |

现有 `OPENSCP_DAWN_SESSION_V1` 仅承载会话 ID 和能力 ID 集合，严格拒绝额外字段，长度上限为 16 KiB。保留旧协议。新适配器协商独立的内部会话版本，绑定本次会话、目标、授权计划指纹、实现修订、选项和空集合语义。仅向可隔离的新子进程传递，超限、损坏、错版本、已有会话或复用进程时拒绝增强，不能退回旧版默认全开。第三方不直接设置内部传输字段。

首次实现按启动生效。进入运行库前准备并复核整份计划，先验证后提交。只有已选分支可改变计算、资源或图形状态。共享资源只处理一次，按固定顺序组合，重叠写入没有明确合并规则时拒绝组合。缓存键包含相关能力、参数、实现版本和输入摘要。切换城市、设备重建和下次启动均不得复用不匹配的结果。

在进程创建前，必需能力无法准备则不启动。进程创建后出现故障时，仅按事先声明的安全边界回退并报告，禁止重复启动、强行中止、运行中静默改方案或改动共享安装配置。没有适配器支持的热切换能力一律标明下次启动生效。

### 状态与错误

- 预览返回 `selected`、`skipped` 或 `blocked`。每个问题附带 `source`、`id`、`code`、字段路径及关联项。稳定原因包括 `player_denied`、`unsupported_major`、`invalid_option`、`dependency_missing`、`conflict`、`not_independent`、`unverified_target`、`not_isolated`、`plan_changed` 和 `preparation_failed`。界面按错误码本地化，保留原始诊断供排查。
- 运行报告单独给出 `accepted`、`observed`、`fallback` 或 `unknown`，注明证据来源与阶段。仅用已有、能关联到目标实例的回执和日志。离线测试、配置写入、选中和实际命中分别展示。未下雨时不能把未观察到雨雾判为失败。
- 模拟和内容兼容项进入可复核的一致性清单。联机条件或存档要求无法确认时保持相关限制。纯视觉项不改变存档身份。

## 6. Dawn 设置和后续开发约定

Dawn 只负责设置界面、授权、方案管理和启动流程。按目录分组展示，独立开关使用统一 Switch，互斥后端用单选，数值由参数范围生成控件。界面同时显示当前运行和下次启动选择，支持预览依赖、恢复原版、按安装保存、导入导出及撤销修改。导出仅含请求，绝不导出本机信任、账号、路径或会话。所有标签、错误和提示提供简中与英文。

**建议实施顺序**

1. 在现有入口实现目录、版本化请求、纯预览、诊断及严格启动契约。先把存量路径全部登记并验证零增强。新版本目录只发布已可独立验证的选项。
2. 以连续日照和寻路作为跨域纵向验证。分别证明“只开日照”“只开寻路”“两者同时开”“全关”四个组合。寻路若仍会带出车道和辅助驾驶，继续拆分后再对外公布。
3. 拆解天气、材质、交通和加载的共享路径，接入缓存、设备恢复、外部工作进程与分项回退。优先测试共享资源影响最大的组合。Dawn 和最小第三方消费者使用同一份目录与请求。
4. 通过现有 EA 发包流程提供测试版。在用户确认之前，明确标注每项的离线和实机验证范围。

**从下一项新能力开始执行**

- 每项变更先登记稳定 ID、主版本、负责人所属职责域、影响范围、依赖、冲突、参数、适用环境、回退和本地化。纯内部修复归属已有 ID，不能借修复新增默认开启的独立行为。
- 公共能力只能通过已解析计划进入执行路径。禁止只加环境变量、INI 键、构建宏或 Dawn 专用分支交付新能力。统一入口完成前，保留明确的关闭路径和独立验证样例，未接入的能力不宣称支持声明式组合。
- 同一主版本保持缺省值、参数单位、行为和依赖语义兼容。改变原有选择的效果范围或新增强制依赖须升级主版本并提供迁移说明。未知选项原样保存在宿主编辑副本中，执行前重新校验。
- 至少覆盖关闭、单开、与共享路径组合、依赖缺失、拒绝或不兼容、旧方案升级和切回原版。对默认 feature、最小消费者及旧版入口做相关回归。验证实际执行路径与未选项不变，不能仅测试 JSON 或编译成功。

| 验收输入 | 必须看到的结果 |
| --- | --- |
| 空方案 + 继承的交通开启变量 | 无可选增强，无多余工作进程。兼容要求独立保留。 |
| 只开寻路 | 无辅助驾驶、车道策略或画面变更。路径和费用对照通过。 |
| 只开动态雨雾 | 不修改雷暴、雨滴、烟雾和晴天云量。地图和普通城市的处理结果分别核验。 |
| 只开连续日照 + 关闭阴影缓存 | 时间驱动与投影同向更新，暂停保持，不改变模拟时间。 |
| 遮蔽未选、选中 0、选中 0.4 | 三种行为分别验证，昼夜窗灯、内景和材质作为回归项。 |
| 同项两来源、不同选项、依赖成环、必需冲突 | 同值只执行一次，冲突和环有可解释的原因，必需失败无可执行集合。 |
| 预览后换构建、会话损坏、已复用进程 | 不执行过期计划，不自动启用旧版组合，不重复创建进程。 |
| SDK 升级新增能力 | 旧方案不启用新项。第三方与 Dawn 对相同输入产生相同结果。 |

### 现有源码依据

- [能力协商](../../openscp-extension/src/capability.rs) 与 [第三方组合测试](../tests/consumer/tests/capability_launch.rs)
- [启动计划](../../sc-launch/src/session.rs)、[目标校验](../../sc-launch/src/profile.rs) 与 [已有会话协议](../../sc-launch/src/adapter.rs)
- [EA 启动器](../examples/lens/Launch49.cs)、[运行库入口](../../../probes/runtime/native_map_runtime/sdk_entries.h)、[交通模式](../../../probes/runtime/native_map_runtime/sdk_traffic_mode.h) 和 [天气资源](../../../probes/runtime/native_map_runtime/sdk_rain.h)
- [单次启动边界](../DAWN-PERFORMANCE.md) 和 [材质分派](../src/resource/material.rs)
