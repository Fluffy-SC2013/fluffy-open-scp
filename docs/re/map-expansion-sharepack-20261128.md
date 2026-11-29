# 分享包地图研究接入：扩图规划基础

2026-11-28。本次仅处理地图；建筑行为、音频与 ArgScript 由其他会话推进。

## 来源与实现对应

来源目录：`D:/ea-games/simcity_offline/entity/SC2013_LargeMap_and_BuildingBehavior_SharePack/SC2013_LargeMap_and_BuildingBehavior_SharePack`。
朋友已完成的 64 位引擎重建和性能成果是后续协作基础；本模块承担 OpenSCP 的地图数据准备。

| 来源 | SHA-256 |
| --- | --- |
| docs/01_Large_Map_4096_Deep_Dive.md | f60961afe78fa8897b1baf17be9bfa2799809aec45e12decf3af9fe24d598950 |
| code/tools/world_eco_region_coords.py | ec2c20fbf8dad549454f2411a3ee46f0f56e7d13e941bb61ade5f60c7cdf400c |

- 文档耦合层 1、2：`map_expansion::plan` 同时派生局部 PlayArea、flatScale 与 mapBounds；垂直范围必须显式传入。示例垂直值只是离线配置，不冒充实际城市读值。
- 耦合层 3：复用 `map_frames::EcoGrid`；不更改原高侧夹取/低侧下溢行为。规划 256 或 512 地形图时分别报告引擎采样乘数 255、511。间距使用端点公式 side/(N−1)，区别于模拟格 side/N。
- 耦合层 4、工具 `world_to_region_l0_tile`：城市区域偏移仅应用一次；复用 RegionTileFrame 的负原点坐标约定。矩形与 tile 做半开相交，输出每张 mip0 tile 的局部像素窗口；中心偏离 tile 网格时允许覆盖九张，不能固定为 2×2。输出是高度场覆盖需求，不表示生态金字塔也已生成。
- 耦合层 5、工具 `lot_lawn_uv`：输出世界坐标 UV 乘数 1/side；要求对应草坪 shader 配合，未修改建筑材质和着色器。
- 耦合层 6、7：明确列出道路/分区初始化、模拟图像/GraphicsMap 绑定、全部相机约束层的契约；不凭输入尺寸宣称这些引擎项已完成。
- 文档第三节：记录交通生命周期/Sink 运行检查需求，不自动调整行为参数。

## 使用

```powershell
cargo run -p sc-properties --example map_expansion_plan -- crates/sc-properties/examples/data/map-expansion-4096.json
cargo test -p sc-properties --lib
```

JSON 输出可供后续地图构建器消费。错误为机器可读 ID；当前没有 UI 接线，不将这些 ID 直接显示为用户文案。JSON 输入拒绝未知字段，避免误拼参数静默失效。

4096 示例结果：PlayArea ±2048、flatScale 2048、eco 256²/16m、地形图 256²/乘数255、草坪 UV 乘数1/4096、四张完整 mip0 tile；每层 32 位模拟格相对128²多196608字节（不含头与其它运行内存）。

## 影响与回归范围

新增 `map_expansion.rs`、JSON example 和示例输入；`lib.rs` 只增加模块导出。现有 map_contract、map_frames、play_area、camera_bounds、region_write 和预览入口保持原代码；不改变保存格式或生产包写回流程。无数据库/启动改动。

定向检查覆盖旧城界外点(1600,-1500)在新格网的采样与回环、retail 2048、4096+256格网、512地形图乘数、偏移城市、完整区域上界、非法尺寸/越界/非有限值。现有 sc-properties 库测试覆盖地图坐标、相机、灯位、区域重建、材质等共享消费者。

本轮结果：5项新增测试通过；库回归130通过、0失败、1项既有 actor 测试忽略（要求本机EP1资产，非地图范围）。JSON入口实际运行通过。

## 后续接线与验收

本轮交付是可运行的扩图数据规划层。尚未接地图 UI/Flow 保存入口、发现实际 SimProperties/map图像/GraphicsMap 资源后生成覆盖包、修改 shader、接引擎适配器或部署游戏。`runtimeVerified` 固定为 false，只表示本轮 OpenSCP 尚无运行期验收，不评价朋友引擎的完成度。

继续实施顺序：真实包资源发现与来源账本 → 对照规划构建地图数据并回读 → 对接朋友引擎的初始化/采样/shader/相机接口 → 用户在一次性城市内验收盒外道路、分区、水电及DataMap、草坪、保存重载与相机。需要同时核对邻接城市地块占用，规划的区域内判定尚不负责城市间冲突。

不启动游戏、不改加载包集合。游戏内效果与完整地图功能验收仍待上述接线完成。
