# OpenSCP MCP 服务端

`openscp-mcp` 是一个本地 stdio 子进程。它链接 [OpenSCP SDK](../openscp-sdk/INTERFACES.md)，无需桌面程序、游戏、账号或模型密钥。模型由 MCP 客户端选择。服务端只提供工具，不监听网络端口。

## 构建与接入

Windows x64 发布包解压后即可使用。先用 PowerShell 的 `Get-FileHash -Algorithm SHA256 <压缩包路径>` 与同名 `.zip.sha256` 文件核对，再将 [mcp.example.json](mcp.example.json) 里的 `command` 改为解压后 `openscp-mcp.exe` 的绝对路径，将配置合并到客户端。该示例只授权格式识别，不授予文件输入、构建或写入权限。

维护者可在 Windows x64 的仓库根目录运行 `python scripts/package_sdk_mcp.py`，构建并回读 ZIP。脚本会用解压后的程序和示例参数执行握手、工具列表和一次 DBPF 识别。

在 SDK 仓库根目录构建。开发时也可以省略 `--release`，可执行文件随之位于 `target/debug`。

```sh
cargo build --locked -p openscp-mcp --release
```

使用支持 stdio 的客户端，将 `command` 换成本机构建结果的绝对路径。以下示例只允许两项操作。

```json
{
  "mcpServers": {
    "openscp": {
      "command": "D:/path/to/openscp-mcp.exe",
      "args": ["--locale", "zh-CN", "--allow", "openscp.format.probe@1", "--allow", "openscp.map.validate-routes@1"]
    }
  }
}
```

启动参数由宿主配置。每次修改授权、语言或输入文件后重新启动此子进程。

| 参数 | 含义 |
|---|---|
| `--allow ID@主版本` | 仅授权只读工具，可重复。默认拒绝全部工具。未知版本或缺少对应输入的工具会导致启动失败。 |
| `--allow-read` | 授权当前所有已注册的只读工具，与 `--allow` 互斥。需要固定范围时逐个指定 ID。 |
| `--package PATH` 或 `--map-package PATH` | 打开一个 DBPF 包供搜索、资源、建筑和地图分析。使用期间不要覆盖文件。 |
| `--asset PATH` | 绑定单个资源，最多 32 MiB。可检查格式、PROP、本地化表、RW4 或交通路径。 |
| `--save PATH` | 绑定 EGB 存档，输入最多 128 MiB。与地图包一起提供时可还原场景或绘制缩略图。 |
| `--source-package PATH` | 为场景还原补充模型来源，按出现顺序读取，最多 32 个。需同时提供地图包与存档。 |
| `--scmod PATH` | 绑定 SCMOD 分发包，最多 512 MiB，供离线查看或完整校验。 |
| `--hdpack PATH` | 绑定 OpenSCP 高清纹理档案，最多 512 MiB，供索引检查。 |
| `--allow-build ID@1` | 逐项授权内存构建，必须提供 `--revision`。可搭配 `--allow-read` 或逐项只读授权。 |
| `--revision TOKEN` | 宿主提供的不可复用版本标识，1 至 128 位 ASCII 字母、数字或 `._:-`。进程存续期间输入保持不变，更换输入时重启并更换版本。 |
| `--allow-write openscp.artifact.write@1` | 允许将当前候选保存为新文件，须同时指定 `--output` 和至少一个构建授权。 |
| `--output PATH` | 宿主指定唯一输出文件。父目录需已存在且可信，拒绝写入 SimCityData 和 SimCityUserData。已有文件不覆盖。 |
| `--map-source-dir DIR` | 原版 SimCityData 源目录，读取 SimCity_RegionTerrain0.package、SimCityDataEP1.package、SimCity_App.package 和 SimCity_Game.package。 |
| `--region-package PATH` | 每个参数绑定一张由 build-region 生成的独立地图，最多 32 张，需提供原版源目录。供构建时查重或汇总注册。 |
| `--map-language en-US`、`zh-CN` 或 `zh-TW` | 地图内文字的语言，默认 en-US，与 MCP 工具描述语言独立。 |
| `--map-locale-package PATH` | 显式提供本地化资源表，默认使用源目录下的 `Locale/<小写语言>/Data.package`。 |
| `--locale zh-CN` 或 `--locale en-US` | 切换 SDK 工具描述，默认英文。 |
| `--timeout-ms N` | 单次调用的协作式截止时间，1 至 300000 毫秒，默认 30000。 |

要读取地图包，将上例的 `args` 改为 `["--map-package","D:/maps/region.package","--allow","openscp.map.list-regions@1"]`。模型只能查询该包的地区摘要，无法指定或切换本机路径。

绑定输入本身不授予权限。`--allow-read` 会随输入和后续 SDK 版本扩大可见范围，包括包内文本和属性值。只需要地区列表时请保留上例的单项授权。

## 构建并保存一张新地图

下面的 stdio 配置只开放海岸预览、海岸包构建和新文件写入。把程序、源目录、语言包和输出位置换成宿主实际路径。示例从 en-US 语言包读取原版表标识，生成简体中文的地区和城市文字。只需试算时移除 `--allow-write`、`--output` 及其值。

```json
{
  "mcpServers": {
    "openscp": {
      "command": "D:/tools/openscp-mcp.exe",
      "args": [
        "--locale", "zh-CN", "--timeout-ms", "120000",
        "--revision", "coast-01",
        "--map-source-dir", "D:/input/SimCityData",
        "--map-locale-package", "D:/input/SimCityData/Locale/en-us/Data.package",
        "--map-language", "zh-CN",
        "--allow", "openscp.map.coastal-preview@1",
        "--allow-build", "openscp.map.build-coastal@1",
        "--allow-write", "openscp.artifact.write@1",
        "--output", "D:/exports/coast.package"
      ]
    }
  }
}
```

在同一个服务端进程中顺序调用以下工具。不要把路径、权限、修订号或原始文件字节放入模型参数。

1. 可选调用 `openscp_map_coastal-preview_v1`，参数为 `{"seed":20270101}`，检查水域占比和高度采样。
2. 调用 `openscp_map_build-coastal_v1`，参数为 `{"seed":20270101}`。读取返回的 `artifactId`、`bytes`、`sha256` 和 `packageEntries`，此时尚未写文件。
3. 调用 `openscp_artifact_write_v1`，参数为 `{"artifactId":"上一步返回的完整值"}`。服务端在同目录暂存、回读并核对 SHA-256，再验证地形、城市、启动数据和缩放图，最后发布。成功返回 `verified: true` 和 `map` 摘要。需要再次分析时，以 `--package` 绑定新文件启动只读进程。

当前配方生成一张 8192 米的单城半海湾候选地图。种子改变地形和森林分布，模板名 `OpenSCPHalfCoast` 和地区、城市资源身份固定。多个种子版本不能并装。首次认领需要支持 8192 米城市的运行环境。回读只确认离线文件，服务端不安装、不启动游戏。

| 构建授权 ID | 输入参数 | 宿主绑定及目标扩展名 |
|---|---|---|
| `openscp.map.build-region@1` | 见下方自定义示例 | `--map-source-dir`，新地区数据包 `.package` |
| `openscp.map.build-registry@1` | `{}` | `--map-source-dir` 和所有 `--region-package`，新共享注册包 `.package` |
| `openscp.map.build-coastal@1` | `{"seed":523}` | `--map-source-dir`，新 `.package` |
| `openscp.map.build-routes@1` | 与 `openscp.map.validate-routes` 相同 | 独立 EcoPathSet，新 `.bin` |
| `openscp.resource.build-property-overlay@1` | `{"tgi":"00B1B104:00000001:00000002","hash":1,"operation":"add","operand":4}` | `--package`，仅包含修改后的同 TGI 属性资源，新 `.package` |
| `openscp.save-editor.build-cells@1` | `{"mapId":42,"edits":[{"x":0,"y":0,"value":5}]}` | `--save`，保留原始或 gzip 编码和未解析尾部，新 `.egb` |

每次获准开始构建会清除前一个内存候选，进程退出后也不保留。单件最多 128 MiB。写入成功后不能重放。并发冲突返回 `artifact.busy`，未知或过期候选返回 `artifact.unknown`，已有文件返回 `artifact.exists`。取消或超时可能与最终发布重合，请先核对输出。地图构建与回读的原始错误仅写入宿主标准错误。

## 自定义地区和多图共存

一组地图由 **每张图一个独立数据包和全组一份共享注册包** 组成。单张自定义图也需要注册包。先为第一张图配置以下进程参数。对输出文件的授权仅限一个新文件。

```json
["--map-source-dir","D:/input/SimCityData","--revision","region-a",
 "--allow-build","openscp.map.build-region@1","--timeout-ms","120000",
 "--allow-write","openscp.artifact.write@1","--output","D:/exports/a.package"]
```

调用 `openscp_map_build-region_v1`。以下示例在西城放煤矿，在东城放地下水，向南挖出海湾，向北抬高山地。

```json
{
  "name": "松涛双港",
  "description": "南湾北岭，双城相连",
  "sideMeters": 8192,
  "seed": 523,
  "biome": "coastal",
  "terrain": {
    "baseMeters": 36, "reliefMeters": 22, "frequency": 6,
    "brushes": [
      {"x": 0, "y": -3000, "radius": 2000, "deltaMeters": -110},
      {"x": 0, "y": 2500, "radius": 2000, "deltaMeters": 240}
    ]
  },
  "resources": [
    {"kind": "coal", "x": -2048, "y": 0, "radius": 580, "value": 50000},
    {"kind": "water", "x": 2048, "y": 0, "radius": 760, "value": 45000},
    {"kind": "forest", "x": 1800, "y": 800, "radius": 1200, "value": 30000}
  ],
  "cities": [{"name": "西港", "x": -2048, "y": 0}, {"name": "东港", "x": 2048, "y": 0}]
}
```

- 新图省略 `mapKey`。保留返回的 `mapKey`，下次传回相同值可改名、调整地形并保留资源标识。也可自定 1 至 96 位英文字母、数字或 `._-`。相同名称和种子不会自动复用身份。旧存档依赖城市顺序和布局，复用身份不保证存档兼容。
- 坐标原点在地区中心，向东、向北为正，单位为米。边长支持 4096、8192（默认）、16384。城市按数组顺序分配地区内 UID，从 1026 开始，每座占 2048 × 2048 米，1 至 16 座，不能重叠或越界。构建器按城市所在行自动连接高速路。
- `biome` 支持 temperate（默认）、coastal、tropical、desert、delta。地形基准高度相对海面。起伏幅度为 0 时生成平地，频率越高，起伏越密。最多 32 个地形笔刷依次加减高度，越靠边缘变化越小。
- 最多 64 个资源圆斑，按顺序覆盖同种资源。数值 0 至 65534，0 可擦除。森林 `forest` 覆盖地区和城市，煤 `coal`、矿石 `ore`、石油 `oil` 和地下水 `water` 写入城市网格，圆斑须覆盖至少一个城市网格点。两组笔刷均可传空数组。

在同一进程用返回的 `artifactId` 调用 `openscp_artifact_write_v1`。生成第二张图时另开进程，将修订号和目标改成 `region-b` 和 `D:/exports/b.package`，可附加 `--region-package D:/exports/a.package` 预查冲突。新图不要沿用第一张图的 `mapKey`。

最后用下列参数启动进程，调用 `openscp_map_build-registry_v1` 并传入 `{}`，核对返回的 `templates` 后调用同一写入工具。

```json
["--map-source-dir","D:/input/SimCityData","--revision","registry-ab",
 "--region-package","D:/exports/a.package","--region-package","D:/exports/b.package",
 "--allow-build","openscp.map.build-registry@1","--timeout-ms","120000",
 "--allow-write","openscp.artifact.write@1","--output","D:/exports/registry-ab.package"]
```

注册工具拒绝重复身份、冲突 TGI 和内含脚本的地区包。它从原版启动器及游戏脚本生成两份共享注册表，城市评分从数据包重新计算。安装集合为 `a.package`、`b.package` 和 `registry-ab.package`。增删或重建地图后按完整集合重建注册包，只保留一份生效。此流程不合并旧版 `build-coastal` 或第三方脚本覆盖包。MCP 只导出文件，游戏内加载需另行验证。

## 只读工具

[SDK 接口索引](../openscp-sdk/INTERFACES.md) 列出 65 个只读工具及 6 个可选构建工具和 1 个写入工具。无文件输入时可授权 29 项，另外 36 项按已绑定输入注册。以 `tools/list` 返回的名称、描述及 Schema 为准。下表列出典型调用。

| 授权项 | MCP 名称 | 参数示例 |
|---|---|---|
| `openscp.format.probe@1` | `openscp_format_probe_v1` | `{"prefix":[68,66,80,70]}` |
| `openscp.resource.identity@1` | `openscp_resource_identity_v1` | `{"type":1,"group":42,"instance":1}` |
| `openscp.map.validate-routes@1` | `openscp_map_validate-routes_v1` | `{"routes":[{"entryId":24789770,"vertices":[[0,0,0],[64,0,0]]}],"smooth":true}` |
| `openscp.map.list-regions@1` | `openscp_map_list-regions_v1` | `{}` |
| `openscp.map.coastal-preview@1` | `openscp_map_coastal-preview_v1` | `{"seed":523}` |
| `openscp.argscript.analyze@1` | `openscp_argscript_analyze_v1` | `{"source":"unitRule R\nend"}` |
| `openscp.package.search@1` | `openscp_package_search_v1` | `{"group":42,"offset":0}` |
| `openscp.properties.inspect@1` | `openscp_properties_inspect_v1` | `{"resource":"00B1B104:00000001:00000002"}` |
| `openscp.rw4.sections@1` | `openscp_rw4_sections_v1` | `{"resource":"asset"}` |
| `openscp.save.grids@1` | `openscp_save_grids_v1` | `{}` |
| `openscp.distribution.verify@1` | `openscp_distribution_verify_v1` | `{}` |

资源选择器只接受已绑定的 `asset` 或包内完整十六进制 TGI。分页每次最多 64 行。预览属性和存档修改仅操作内存副本，只读的海岸预览仅返回采样与统计。

接入新工具时，在 SDK 或宿主中注册 `ToolSpec` 和执行器。服务端通过 `sdk_tools_for()` 或 `sdk_tools_with_builds()` 及 `ToolContext::grant/list/bind/execute` 统一处理版本、参数、授权、执行和回执。读、构建和写入权限相互独立。工具名称和输入输出 Schema 直接来自已授权的描述符。

## 协议与验证

- 每行一个 UTF-8 JSON-RPC 消息，单条请求最多 256 KiB。标准输出只发送协议消息，帮助和诊断使用标准错误。输入流关闭后等待已接收的调用结束并退出。
- 支持 [2026-07-28 的逐请求版本声明和发现](https://modelcontextprotocol.io/specification/2026-07-28/server/discover) 与 [旧版握手](https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle)（2025-11-25、2025-06-18、2025-03-26、2024-11-05）。仅声明 tools。支持 `ping`、`tools/list`、`tools/call`、`notifications/cancelled`。每进程最多 4 项并发，每秒最多 32 次调用。
- 成功返回 JSON 文本，城市缩略图返回 PNG 图像。支持结构化结果的客户端同时收到与工具输出 Schema 一致的 `structuredContent`。未授权工具与未知工具均返回 `-32602`，参数校验及执行失败使用 `isError: true` 和 SDK 错误代码。取消只影响目标调用，协作式停止，取消后不再发回该调用的结果。
- `cargo test --locked -p openscp-mcp` 通过实际子进程验证协议、权限隔离、异常恢复和合成地图包。测试均在离线环境中运行。提供 `OPENSCP_HALF_COAST_SOURCE_DIR` 和对应 en-US 语言包后，用 `cargo test --locked -p openscp-mcp --test stdio coastal_package_created_and_reopened_through_stdio -- --ignored` 验证实际地图构建、导出和重新打开。
