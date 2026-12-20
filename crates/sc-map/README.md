# sc-map 地图编辑器后端基础设施

`sc-map` 是独立 Rust workspace crate。纯数据处理不依赖 Tauri、数据库、游戏安装或存档。现有 `sc-properties::region_authoring` 半海湾构建路径保持原样。

## 数据契约与入口

- `MapDocument` v1：高度场、生态图层、路线、中英文词条名称；JSON 保存/载入均执行验证。未知字段拒绝，防止静默丢失编辑数据。
- 坐标：世界 XY 平面、Z 高程，单位米，栅格南行优先。原生高度为 `(Z+1024)*32`。图片导入显式翻转北起始行；16 位灰度保留精度，8 位展开。
- `Terrain::noise/from_grayscale/import_image/brush/simulation_maps`：确定性 value noise、灰度 PNG/JPEG、局部平滑升降笔刷、2×2 地面与水厚度派生。噪声与笔刷是编辑器算法，并非原版实现迁移。
- `EcologyLayer::paint`：森林、沙漠、煤、矿、油、地下水独立图层。原生 ID 来源 `sc-properties/src/region_map.rs:641–644`、`region_authoring/forest.rs`。所有密度限定 0..65534。沙漠保留表面遮罩，不伪造 EcoMap ID。
- `MapDocument::patch_ecology`：基于现有解析器和 `patch_maps` 修改相同尺寸的既有原生图层，环境不符、缺图层、沙漠均拒绝；保留单位、路线、zone、历史及尾部。森林完整渲染还需要 ED mip 写入，此 API 只提供城市 EcoMap 更新。
- `transport::encode_paths`：道路、铁路、水路和调用者解析的航线类型共用 EcoPathSet v6；共享节点和闭合邻接环，路口必须断开路径，拒绝退化段、NaN、溢出切线。按 `probes/runtime/half_coast_transport_r2.py::encode_paths` 原顺序移植编码。不会自动创建入口单位或猜测飞机类型。
- `artwork::entry_png`：从文档高度场生成 PNG 词条基础图，北向上；目前是地形俯视图，不是游戏渲染器截图。
- `vanilla_artwork`：离线 Vanilla 风格等距预览渲染器。区域选择图 1280×720（`IsometricMap`），城市图标 350×245（`<template>_<uid>_Zoom`）；输出透明底、等距地形块、切面、投影与公路/铁路线。可选传入原版地形细节贴图、`beach_foam` 与森林模型；缺失时回退程序化材质，因此不依赖游戏安装。方向与 Vanilla 一致（上角 NE、右 SE、下 SW、左 NW）。原版森林 `MapModel` 网格按森林密度确定性实例化并光栅化（区域 LOD ≤420 tri/棵，Zoom 全网格；带 z-buffer、太阳法线着色与接触阴影），缺失/损坏时回退程序化树冠。地形/水体/阴影颜色按 Vanilla 参考校准。

## 离线调用

`cargo run -p sc-map -- document.json NEW-output-directory`

先验证、编译全部内存产物，再创建新的交付目录；现有目录不覆盖。输出 `document.json`、大端 `height.u16be`、`paths.v6`、`simulation.json`、`entry.png`。该命令产出编辑器中间件，不生成可直接部署的 DBPF。

## 集成边界和验收

本次是地图编辑器数据与处理基础层；没有更改现有游戏包、Tauri Actions 或数据库边界。后续编辑器必须连接区域地形切片、森林 ED mip/沙漠材质、运输入口单位与 DBPF 图片登记，才能构成任意地图的完整部署流程；不可仅将中间产物标为游戏可用包。航空采用原生资源选择而非新增固定航线假设。森林的 EcoMap 更新也不能单独作为森林渲染验收。

静态回归：`cargo test -p sc-map` 覆盖 JSON 保存回读、灰度方向、噪声确定性、笔刷、资源写回、原生路径独立解析、非法路口、图片与 CLI；`cargo test -p sc-properties --tests` 覆盖既有地图、地形、bootstrap 等测试。

未进行游戏部署、冷启动、3D UI 或实时图层切换验收。现有库包含一个原有 ignored 测试；游戏运行验收须由用户启动并确认。

## 已补齐：半水湾完整样本配方

`half_coast` 模块新增 `half-coast-8192-r22-forest-v1`：组合原版来源、旧地形与已验证森林生成器、原生 starter/portal 图、R2.2 交通路径、DataView Swarm 扩展，以及可复现 gzip/DBPF 写盘。经独立 Rust 构建，得到与最新森林样本相同的 SHA-256 `b4006bba97f5b26e34b072e91ed68b8156670e2ff8fedf19429923cc203fccc1`，714 个资源完全一致。

正式工作流使用 `workflow: half-coast` / `map-recipe` 节点，并经原有 package.json → schema → Actions 构建。旧的通用文档 CLI 仍输出中间数据；完整配方与通用文档 CLI 的验收范围不同。详情见 `docs/re/half-coast-reproduction-20261129.md`。沙漠仍暂缓；任意地图的自由编辑尚需独立适配，不能将本配方的通过扩展为全部配置的运行验收。
