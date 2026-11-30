# 地图算法层与 Monaco 配置展示

## 生成与编辑顺序

地形算法／灰度图建立基底 → 地形笔刷 → 资源算法层（按列表顺序）→ 局部资源笔刷。资源算法层覆盖整张地图，不依据地形高度或海平面裁剪——地形只决定陆地形状，资源分布完全是作者的自由配置（允许全图辐射、全无植被、无水等组合）。局部笔刷仍按作者的明确操作修改资源，不被重新生成的算法覆盖。

`crates/sc-map/src/procedural.rs` 提供确定性值噪声、Perlin、fBm、山脊分形和 Worley 细胞噪声；同样的种子和参数产生同样的样本。支持细节层数、强度衰减、频率倍率、域扭曲、数值偏移；地形另有振幅和频率。旧版无 noise 字段的噪声文档继续走原算法。

每个资源层独立保存 id、资源种类、启用状态、种子、频率、噪声参数、阈值覆盖、最高浓度及叠加方式。可创建最多 16 层，同一资源可以多层叠加，支持替换、取较大值、累加、排序和禁用。森林、土壤、地下水、煤、矿、油、辐射和地面污染可建立算法层；风向与风力强度保留原来的独立工具，后端也禁止将其注册为资源算法层。沙漠继续暂缓。

## 持久化和 UI

- 编辑文档新增可选 `generation.noise` 和 `resourceLayers`，继续通过 package.json 的 map_editor 指针、内容寻址 schema 文档和原子保存机制管理。旧文档读取时使用 None／空列表，默认序列化省略新增空字段。
- 地形生成页可直接选择算法及调参，展示北向上的生成高度图和实际高度范围。图像来自 Rust 采样结果；不是前端另写一套近似算法。
- 资源生成页和右侧“生成层”共用 `MapResourceLayers`。分别展示原始噪声与经过陆地裁切的当前层分布，并显示实测陆地覆盖率；阈值参数不冒充实测覆盖率。
- 组件树列出已创建的算法层，点击可进入对应层。所有开关复用共享 Switch，中英文文案同步维护。
- 高级 JSON 使用现有 `MonacoEditor`，保留只读展示语义，包含当前未保存的编辑文档、配方和元数据。左侧 schema 文件预览也继续使用 Monaco。

新算法、资源生成层与自定义笔刷仍属于编辑草稿。原生写包继续受既有验收闸门保护；本轮不以预览和保存测试替代游戏运行验收。

## 验证证据

- `generation-kernel-tests.log`：确定性、不同算法／种子、值域和参数校验通过。
- `generation-native-tests.log`：5 项通过，包括陆地遮罩、层叠加／禁用、风排除、文档回读、笔刷覆盖与灰度图兼容。
- `generation-flow-regression.log`：15 项通过，包含旧项目、路径保护、输入指纹、DBPF 写盘、未支持编辑阻止构建。随后显式运行 Titan Gorge 旧地图流程，`generation-retail-map-regression.log` 1 项通过：341 个资源、4096² 高度样本不变。社区资产包回读测试未指定 `SC_FLOW_ASSET_PACKAGE`，保持 ignored；本轮未修改其构建分支。
- 显式启用默认编辑文档构建验收：`generation-baseline-reproduction.log` 1 项通过，重新核验参照哈希并生成整包逐字节一致的半水湾样本，SHA-256 为 `b4006bba97f5b26e34b072e91ed68b8156670e2ff8fedf19429923cc203fccc1`。
- `generation-ui-final.log`：算法、资源层、Monaco 与地图工作台 7 项通过。`generation-ui-tests.log` 中原入口路由 6 项和建筑配置 1 项通过。
- `generation-typecheck-final.log`、`generation-lint-delivery.log` 及 diff 空白检查通过。
- 浏览器夹具使用实际 Rust 算法模块生成的数据，分别检查地形页、资源页、中英文切换与 Monaco，`generation-visual.log` 无 pageerror。图像为 `generation-terrain.png`、`generation-resources.png`、`generation-monaco.png`、`generation-resources-en.png`。夹具检查与真实桌面／游戏操作分开记录。
- 桌面按规定运行 `npm run dev:desktop` 完整重建（`generation-desktop.log`，7m46s），使用新后端打开独立项目 25：`D:/openscp/mods/地图编辑器验收-20261130`。在 Develop 的 package.json 页选择 fBm、把振幅改为 96 米、添加森林算法层并保存；核验磁盘文档后刷新桌面，三维地形及组件树重新加载该层，表单回读 fBm／96 米／5 层细节，Monaco 实机行号与高亮正常。参数快照在 `generation-desktop-saved.json`。未操作既有用户项目，保留该测试项目供复核。

本轮没有部署游戏包、启动 SimCity，或修改 SQLite 启动边界。

## 侧栏间距修正

生成层组件复用到侧栏时，旧滚动区只有上下 padding，原有组件各自负责左右间距，导致新组件内容贴边。为侧栏实例增加独立容器间距：上 8px、左右 12px、下 16px，项目配置页的间距保持原有规则。`padding-visual.log` 实测左右内缩 12px、无横向溢出、无 pageerror；`padding-lint.log` 通过，截图为 `generator-padding.png`。
