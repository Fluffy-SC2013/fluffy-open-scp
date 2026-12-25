# 半水湾最新森林样本的 Rust / Actions 完整复现（2026-11-29）

## 参照身份与初始结论

先查构建/部署台账 `D:/ea-games/simcity_offline/test-archive/MANIFEST.md`，再分别计算实际部署包和不可变交付样本 SHA-256。确认二者均为：

`b4006bba97f5b26e34b072e91ed68b8156670e2ff8fedf19429923cc203fccc1`

- 实装：`D:/ea-games/simcity_offline/HalfCoast-JointTest-20261129/SimCityData/000_OpenSCP_HalfCoast_8192_Claim.package`。
- 交付：`tmp/half-coast/noise-forest/000_OpenSCP_HalfCoast_8192_Claim.package`。
- 样本采用 seed 523、zh-TW 词条。未将旁边的 generated.package 当成参照；其 SHA-256 为 `6fcfe2a5726da2d10d6b777963dbf5cb508a09cdb135f10bec763687f2e9256c`。

补齐前，现有 coastal_region 生成器不能复现。首次以 zh-CN 构建的候选为 `4fe1a39cf0fa9b0b513558c6934609091476e77e3190179b62e9b4726236e6aa`。先按资源比较定位缺失，再按样本实际语言修正配置，未把语言差异当作模拟缺陷。

| 差异 | 补齐处理 |
| --- | --- |
| 新城只有税收控制器，缺少 11 个原生初始控制器/边界/交通入口 | 新增 lossless `region_state::authoring`，按原版 donor 的明确 slot + property ID 选取记录，保留 bins/编码/连接，重映射槽位、UID、map UV 和位置 |
| 只有一条高速路径 | 使用既有通用 EcoPathSet v6 编码器输出 R2.2 的 8 条道路/主航道/近岸捕捉/连接/铁路路径，含闭合邻接环；船入口及航道统一为海平面 +7m |
| 缺少三档 Swarm DataView 资源 | 结构解析 Distribute v5 与 MapResource v0，逐档核验并扩展 3 处 distribute 与 6 处 map bounds；不搜索替换任意浮点字节 |
| 地图包混入共享 Launcher / Panel 脚本 | 从地图包分离共享 UI 提供者，以有效运行库作为显式依赖，只修改地图登记，保留跳过片头、镜头配置与完整面板 bundle |
| gzip / DBPF 写盘布局不同 | 新增独立、固定版本的 zlib-rs 0.6.9 level-9 gzip 编码及历史 end-index / commit=1 布局；不修改旧通用 DBPF writer 或 flate2 后端 |
| 语言配置不同 | schema 保存 en-US、zh-CN、zh-TW 四项词条；本样本选 zh-TW，按原有 BOM/CRLF 和键顺序写入 |

森林/ED、地形、图片和其它已相同资源继续沿用旧生成器；没有重新设计森林算法。

## 正式基础设施入口

新增 `workflow: "half-coast"`，节点为 `map-recipe` → `output`，recipe 为 `half-coast-8192-r22-forest-v1`。不是把成品参照包当静态资源复制，也不依赖 Python probe 参与构建。五份原版来源包（terrain / ep1 / app / game / locale）、两个有效共享 UI 来源、seed、各语言词条、已验证 forest 和 artwork 配方全部保存在 schema，并登记到 package.json 的 map / dependencies。

保存入口仍为已有 `save-node` / `map-project-save`；Actions 仍从保存项目 revision + 输入指纹 ticket 构建。新配方不能与旧 map-source/height/resources/roads/city-slots 等写入节点混合，不降级或绕开原有未验证写入闸门。共享 UI 资源单独输出并记录哈希，不部署另一份 Panel 运行库。

独立库入口：`sc_map::half_coast::build`；正式 schema adapter：`src-tauri/src/mod_flow_map_recipe.rs`。`region_state::authoring::assemble_new_city`、通用路线编码和结构化 Swarm bounds 处理可独立复用。

## 回归范围与产物

测试 `mod_flow::map_recipe::tests::saved_project_reproduces_latest_half_coast` 从初始化工程、保存 schema、package 登记、生成 Actions ticket，到正式队列构建、DBPF 写盘和回读全程执行。测试先验参照哈希，然后断言全包字节及 714 个资源逐项一致，并核验 341 张 ED。另覆盖旧项目改 seed=524 / 切换 en-US 后重建、过期 ticket 拒绝、共享 Launcher/Panel 资源保持现有有效运行库内容。

测试数据与日志：`tmp/half-coast-reproduction/`。`initial-comparison.json` 保留补齐前的原始比较结果；`full-build.log` 保留独立 Rust 配方的成功哈希；正式 Actions 的结果由最终 `actions-final.log` 与复现项目 `build.json` 记录。

本轮不部署、不启动 SimCity、不改变任何存档、运行库或游戏 EXE。全包字节一致证明该地图包与已验证样本的数据一致；不是新增游戏冷启动或昼夜渲染的实机验收。

## 最终验证结果

最终正式入口产物：`tmp/half-coast-reproduction/project-acceptance/build/b4006bba97f5b26e/mod.package`。与交付样本、实际部署包三者 SHA-256 完全相同，均为 `b4006bba97f5b26e34b072e91ed68b8156670e2ff8fedf19429923cc203fccc1`。机器报告：`tmp/half-coast-reproduction/comparison-final.json`；没有缺失、额外或变化的资源。

共享 Launcher / Panel 的输出资源 SHA-256 分别为 `0a9ad4e21846f005cf9c90800bf2599fffbd3faf006c535ac77731323bbcabd3`、`8e2a461230576d4f365b7ccaa23746e4ba7dc1627ee46fcff1d4a174d7facad8`，均与当前有效共享包中的对应资源字节一致。共享完整包本身没有重建、替换或部署。

- `actions-acceptance.log`：正式保存项目 / Actions 完整复现 1 passed，含 seed / 语言切换与过期 ticket 失败路径。
- `workflow-acceptance.log`：21 passed，5 ignored；其中新完整复现与原版地图各 1 个随后显式启用通过，另外 3 个依赖 Blender/用户场景或社区资产，未运行。
- `queue-acceptance.log`：3 passed。
- `retail-acceptance.log`：原有原版地图 341 张高度切片 / 4096² 样本回读 1 passed。
- `library-regression.log`：dbpf 29 passed；sc-map 4 passed；sc-properties 144 passed、1 个原有 ignored。
- 新应用测试编译通过；测试副本沿用既有 Common Controls v6 manifest 运行方式，产品启动和 SQLite 边界未动。`cargo fmt -p sc-map --check`、`git diff --check` 通过。

复现测试会随后在同一工程保存 seed 524 / en-US 来覆盖已有工程修改场景，因此工程当前 package.json 是该第二配置；基线 523 / zh-TW 的全部 schema 与输入指纹已保存在上列基线产物旁的 build.json 中。
