# 原生 8K s2：中央地形、地面与分区调查

## 用户运行证据

2026-12-08 用户确认兰州 s2 能在未修改的正版 EXE 下进入城市，外围可铺道路。
实装地图 SHA-256：`a1318e4031d595a5383dddb327f886924c19a80fe868fbb48ca8ecb6c3aec4bf`。
这证明此安装环境的无 Frontage 加载链成立，不代表整个 8K 城市机制已验收。

剩余现象：中央 2048 米有等比例缩小地形覆盖、中央道路判定异常、建筑地面缺失、RCI 无法绘制。
用户进一步确认资源在正确位置存在；除风力外资源图层显示被缩到中央。不得为修显示而移动资源数据。

## 补丁是否遗漏

`crates/sc-map/tests/native_surface_audit.rs` 只读实际部署包，对照正版 `SimCity_App.package`
生成当前 `runtime_targets::surface_entries(8192)` 的预期改动。
8 个 RenderScript 和 4 个像素 shader 库的全部必需改动字节存在：每个 RenderScript 49 字节、每个 shader 库 587 字节。
这涵盖控制图尺寸、采样修复、controlDecalPS 及已有 lot/overlay/selection UV 修正。
不是完整 shader 库逐字节等价：库中非本补丁范围的版本差异存在，不能误报为漏补丁。
SimCityData 顶层其他包未发现这 12 个 TGI 的第三方覆盖者；此检查不证明运行中 GPU 实际选用哪个程序。

## 中央缩小地形：城市写回区域的覆盖范围

仓库反编译来源 `docs/source-code/SimCity-dev-ida.c:229938`，`cTerrainPage::StampTheMaps`：

- 区域 tile 宽度为 `2048 * (1 << mip)`，这是区域瓦片单位，不应一概乘四。
- 城市来源左下角却固定使用 `mPosInRegion - 1024`。
- 写回宽度固定为 `1 / (1 << mip)`；因此覆盖的世界宽度仍是 2048。
- 完整 GroundSurface 高度纹理及 combinedEcoMapRT 被写入上述范围。

该公式能解释为何完整 8K 城市图被缩成中央 2K 的一份；扩大配置中的 FlatScale 并不改变此函数的写回几何。
旧 `probes/runtime/edgewater_surface_stage.py` 的 stampHalf/stampWidth/stampAlign 补丁正是在单独修此路径；s2 没有承接它。
这是源码与截图相吻合的原因定位，尚未通过修改单一变量的正版运行实验确证。

## 建筑地面：控制图生产投影仍为原版范围

同一来源 `cGraphicsZone::DrawLayer`（853318 行）在 top-down 分支创建 `SetOrthoView(1024,1024)`。
`cGraphicsGame::RenderPathsTopDown`（756905 行）也独立使用该范围。
地图包现有 UV 修复将消费端改为 `1/8192`，但不会自动改变 CPU 创建的俯视相机与裁剪。
因此“控制图分辨率扩大 + 采样 UV 扩大”并不保证生产端覆盖全城；这是地面缺失需继续验证的具体断点。
旧 `edgewater_control_stage.py` / `half_coast_stage.py` 另有 controlExtentX/Y 修正，不在 s2 配置补丁中。

## RCI：PlayArea 扩大不等于分区索引扩大

同一来源：

- 809585：`cZoningGame` 用 PlayArea 初始化索引，但最后参数始终为 256 米。
- 1073589：`cZoningGrid::Init` 只清理 49 个分块。
- 1074530 附近：AddOrUpdateParcel 将按 256 米计算的索引强制夹在 0..6，线性槽位 `x + 7*y`。
- 1073424：PointQuery 除了分块范围，还有每 32 米的固定 mask 坐标；只增大分块尺寸也不完整。

现有 coordinate_replay 对 s2 的 ±4096 范围重放：中心 `(0,0)` 理应索引 `(16,16)`，实际插入 `(6,6)`；
`(2048,0)` 理应 `(24,16)`，也落入 `(6,6)`。二者的局部偏移为 2560/4608 米，远超原 mask 范围。
这证明现有索引算法不适配扩大的范围；不是资源缺失，也不只是分区颜色没显示。
回放没有捕获用户此次鼠标操作和真实 parcel，不能声称每次放置失败都已逐指令确认。

## 验证与下一步边界

- 实装 surface audit：1 条通过。日志 `tmp/map-native-packaging-20261208/s2-surface-audit.log`。
- 现有 zoning_grid_contract / zoning_grid_queries / zoning_polygon_raster / zoning_raster_evidence：20 条通过。
- 坐标回放：`tmp/map-native-packaging-20261208/s2-zoning-replay.json`。
- 未启动游戏、修改 EXE、替换地图、移动资源图层或更改用户存档。

后续无 EXE 修改路径需分别解决 stamp 的生产范围、控制图生产/消费投影、分区索引存储和查询。
应先检查可配置的 RenderScript/material/native 接口；找不到入口不能假称改一项 package 属性即可解决。
以上源码是开发版反编译与旧修复的交叉证据，不把其地址当成当前正版地址。
