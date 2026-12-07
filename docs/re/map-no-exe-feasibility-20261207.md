# 新地图免修改 EXE 路径核查（2026-12-07）

目标分为两条：原版区域加若干原版规格 CityBox；区域与 CityBox 同尺寸的大单城。
两者均先找资源配置入口，不因已有补丁而推定必须改 EXE。

## 证据与结论边界

本轮只读磁盘 EXE、社区反编译镜像和仓库代码；没有启动游戏、部署、修改
EXE 或存档。已验本机原始零售镜像 SHA-256：
`2b0aff527baa3aa536aca6c68332c208d1dbd904695f0f985d17d56b128d48ab`。
以下指令地址为该镜像 VA，不适用于未经比对的正版发行版本。

社区镜像位于用户提供的 `opensc5_map_copy` 目录。其 manifest 指向
`SimCityDocs/dump/SimCity.decrypted.exe`，没有提供该目标的 SHA-256。
不能直接把镜像函数 VA 当成本机补丁地址。例如镜像 Scripts::Init 标注
`005FADC0`，本机读取 CellBounds 的指令实际在 `005FA666`。
镜像中的字段名、虚表候选和 ABI 零警告也不是行为正确性的证明。
本记录不收录社区源码，遵守其本地离线要求。

本机复核脚本与输出留在 `tmp/map-no-exe-20261207/`：
`inspect_sites.py`、`retail-sites.json`、`find_properties.py`、`properties.txt`。
脚本先校验镜像哈希，再读 PE 与反汇编，不写游戏目录。

## 原版区域与多个 CityBox

静态证据支持走纯资源包路线，尚未发现原版规格新区域需要修改 EXE 的理由。
这不是任意正版版本、联机模式或完整新区域的运行验收。

社区 `GB/cLocalTemplateManager/GetTemplate.cpp` 和
`GetRegionTemplateGroupFromTemplateId.cpp` 都按属性组 `95F4AEF0` 枚举
模板，再从模板 metadata 读取 key；没有在这两个入口看到固定地图名称表。
已有离线 UI 链通过 RegionTemplates 请求模板，详见
[消费者记录](map-consumers-ui-bridge-camera.md)。

原版路线的候选应保留原版网格、物理分配、脚本身份和道路配方，给新区域、
城市环境、模板、元数据与自有资源分配独立身份；逐城同步 CityList、
metadata.map.cities、boxes、site/bootstrap 绑定及城市裁片。跨城路线表和
伟工关系应按原版结构保留或重建，不能套用单城删除逻辑。

现有实现不能作为这条路线的完整构建器：

- `mod_flow_map_editor::ensure_build_dimensions` 只放行 8192/16384 米区域和
  8192 米城市，挡住原版 2048 米 CityBox。
- `map_editor_terrain::{eco_side, city}` 与裁片路径只消费第一座城市。
- `map_recipe::build_draft` 只构建一次城市 overlay。
- `region_authoring/retail::template_entries` 主动缩减为一个城市、清空伟工，
  写空路线表；single_city_trade_ui 专门跳过缺失的外部城市。
- `map_recipe::input_paths` 仍要求 LauncherTweak 与 Uni Panel 来源。
  这属于当前配方依赖，不能认定为所有原版新地图的引擎前提。

应新增原版多城配方，保留已验证半水湾路径；先做原版拓扑的新身份克隆，
再做地形和布局变化，分别验证模板枚举、逐城认领、切城、交通、保存重载。
不把单城贸易回调补偿带入正常多城结构。

## 大单城：原生配置入口与现有补丁

| 项目 | 直接证据 | 对免 EXE 路径的含义 |
|---|---|---|
| 模拟网格 | 本机 `005FA666` 读取 int[] `0D4AE7FE`，将两项写入脚本尺寸；`005E8617` 复制到实例 | 网格不是纯硬编码，需研究独立脚本身份与加载版本 |
| PlayArea | 社区 `GB/cEcoGame/InitGame.cpp` 从 SimProperties 读取 `07E0AC05`，据范围和格数计算 PlayCell | 存在原生入口，不能只改 bootstrap 的环境 ID |
| 分区阻挡网格 | 本机 `006EFEBC` 同样读取 `0D4AE7FE` | 原有 zoning 补丁是在使实例尺寸与共享脚本尺寸一致；不能据此证明所有构建都需要它 |
| 地形半幅 | 本机 `00BE85A1` 查询 `B8F6B4CF`，`00BE85D2` 调用 setter | 可由配置改变，但对象为共享标量，切城恢复和配置隔离仍需核验 |
| 碰撞比例与偏移 | 本机 `00688BD9`、`00688BEF` 读取 `094C1884`、`094C1885` | 不是全靠补丁写入；需追踪属性所属脚本及与可见地形一致性 |
| 物理高度图初始分配 | 本机 `00BF116B` 为 `push 0x100`，随后分配调用 | 已确认该入口固定分配 256；未证明后续不能重建，也未证明所有尺寸都必须扩大分配 |
| 道路控制图投影 | 本机 `00680C23`、`00680C41` 加载常量地址 `00D1E184`，值为 2048 | 该入口没有直接读取 CityBox 宽度，仍是大城纯配置路径的实际障碍 |
| 城市地形回写区域 | 本机 `00C03D3A` 加载 `00CFE2D4`，值为 1024；surface 补丁另改源 footprint | 需查是否有另一条原生可配置路径，不能只保证初始地形正确 |
| 道路整地默认参数 | 本机 `00661240` 先请求 slot 730；仅在空结果时使用 `00DFAACC` 的 `(1,0,1/2048,0.5)` | 默认值补丁可能被显式参数替代，但参数提供者、作用域与各变体尚未闭合 |

这些证据不足以宣布可以移除哪一段在用补丁。关键区别是：原生入口存在，
不代表独立新地图已经能以正确作用域调用它。

`InitGame` 的 PlayArea 来自脚本 SimProperties；地形半幅来自 terrainConfig，
不是任意城市环境属性。开发版初始化通过 NonSimProperties 的 `0B105D2C`
定位地形键，按其 group 读取 `terrainConfig`；历史零售追踪也记录相同链。
独立 NonSimProperties/terrainConfig group 是候选隔离方向，仍需核对零售完整
加载链。仅重命名当前地图环境和模板并不会自动创建独立脚本配置。

`GB/global/GetCurrentGameScripts.cpp` 还查询脚本版本信息与缓存：给 bootstrap
随意换一个 gameID，不能证明新脚本就会被接受。不要全局覆盖原版脚本的
CellBounds、PlayArea 或 terrainConfig 来伪装单张地图支持。

## 任意米数的剩余约束

当前运行契约把 F0 像素数乘 8 当成米数，只接受 256/512/1024/2048 像素；
安装器只放行 8192 米并为新环境扩展固定 16 个运行门。这是工具支持范围，
不是引擎任意尺寸可行性的证明。

原生 CellBounds 数组入口本身不强制二次幂，但不能由此推出下游 Morton、
EcoMap、路径分块和序列化均支持任意格数。当前 region_zones 与 map_expansion
工具也另有二次幂约束，应分别验证引擎约束与工具约束。

社区 PointSampleCachedHeightMapTile 显示固定 8 米步长、256 行跨度和 2048 米
缓存块。任意可建米数、内部网格像素数和存储分页必须分开设计；改变格宽
会影响固定步长消费者，采用填充域又需要验证可建边界、采样、交通和保存。
两种方案目前都不能仅靠静态包检查宣布可用。

## 后续最有辨别力的验证

1. 原版规格：建立独立身份、保持多城拓扑的纯 package 候选，使用未修改
   的目标版本游戏验证；不依赖 Frontage 启动文件或大城共享 shader 修复。
2. 大单城配置隔离：核对脚本注册、SimProperties、NonSimProperties 和
   terrainConfig 的完整选择链；证明另一座原版城的配置不变。
3. 对 slot 730 显式参数、物理图后续重建、控制图投影和区域回写分别找
   原生替代入口。没有替代入口的项才进入最小运行适配候选。
4. 固定 XY 捕获施工前、拖动、取消、确认、重载的可见 Z、碰撞 Z、道路 Z、
   控制图尺寸与 UV。不得把已有切线修复或历史 trench 原因直接当成当前坑洞根因。

运行验收由用户启动游戏；先主菜单冷启动，再使用一次性城市。
“未修改磁盘 EXE 但运行时注入”仍属于代码适配，不应表述成纯资源兼容。
正版离线与在线服务的兼容性分别验收；当前没有在线自定义区域的证据。
