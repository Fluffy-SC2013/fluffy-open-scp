# 地图编辑器：面向作者的信息面（降低心智负担）

原则（用户 directive，2026-12-01）：地图编辑器只回答两件事——这个区域长什么样、有哪些资源。道路高程、桥隧分类、路口连通、区域链接、路网对齐等游戏机制一律由构建器负责，不暴露给作者。

## 本轮改动

1. **资源图层预览（toolbar）**：3D 视口工具栏新增「资源图层」选择器（无 / 森林 / 地下水 / 土壤 / 煤炭 / 矿石 / 石油 / 风）。选择后直接在地形上叠加该资源的数据视图（`MapViewer3D` 的 `activeResource` → 地形材质等值色带；风显示箭头）。选择资源笔刷绘制时，笔刷资源优先，松开/取消笔刷后回到预览选择。
2. **路径检查器改为平面规划**：
   - 路径点只编辑 X/Y，不再暴露 Z；高程、贴地、桥梁与隧道由构建器按地形求解（`solve_highway_or_rail`）。
   - 移除「贴地」开关：路面类路径（highway/road/rail）天然贴地求解，水上/空中路径按类型固定高程；已有文档保留其 `snapToGround` 字段语义，新建路径仍由 `appendRoute` 自动设置。
   - 增加说明文案 `mapEditor.routeHeightHint`：高程、桥隧与贴地由构建器按地形自动求解，这里只规划走向。
3. 语言包同步：`resourcePreview`、`resourcePreviewNone`、`routeHeightHint` 中英文均补齐。

## 验证

- `npx vitest run src/pages/studio/components/map-editor src/components/map`：20 个文件、61 项通过（含新增 toolbar 资源预览与平面规划检查器测试）。
- `npx vue-tsc --noEmit -p tsconfig.app.json`、`npx eslint src/pages/studio/components/map-editor src/components/map` 通过。

## 后续可继续收敛（未做，待确认）

- 生成面板仍有噪声数学参数（frequency/octaves/persistence/lacunarity/warp）与旧 base/amplitude 字段；建议收进「高级参数」折叠区，默认只保留生成方式、种子、最高海拔与海平面。
- 资源生成器面板的噪声参数同理。

## 区域平整笔刷（2026-12-01 追加）

手工多次「抹平」落点慢，且局部仍会残留起伏。新增一种地形笔刷 **区域平整（flatten）**：

- **操作**：选中「区域平整」笔刷，在地形上拖动圈定范围；一次拖动是**一个笔迹**（撤销一次即整块回退）。需要另起一块平地时点检查器里的「开始新的平整区域」；切换笔刷或保存也会自动另起。
- **算法**（`map_editor_terrain::flatten_region`）：把拖动路径上每个笔头（半径内）的圆做**并集掩膜**，半径内侧 50% 为完全覆盖、外侧用 smootherstep 渐变到 0；取掩膜内高度的**中位数**作为统一高度；按「平整力度」（0–100%，映射到 0–512）把每个格子拉向该高度。外缘渐变保证平台与周围地形平滑相接，不会形成新的陡坎。重叠笔头自动去重（25% 半径），文档里每个拖动最多保留 4096 个控制点。
- **力度**：检查器显示「平整力度（%）」，100% 即掩膜核心区完全等高；低于 100% 时按比例靠近统一高度，可重复叠加。
- **一体化**：编辑器预览、构建（`apply_strokes`）与保存烘焙（`bake_height_strokes` 的 `HEIGHT_KINDS`）使用同一算法；保存时平面随地形一起烘焙成 16 位高度图并清空笔迹。

验证：Rust 单元测试 `region_flatten_levels_the_painted_area_and_blends_its_rim`（核心区等高、远处不动、力度 0 无操作）；前端测试「flattens a dragged area as one stroke and starts a new area on demand」；地图编辑器与地图组件 20 个测试文件、62 项通过；`vue-tsc`、`eslint`、`cargo check` 通过。

## 地图图片按用途上传（2026-12-02）

对应 AGENTS.md 的「地图图片来源与配置入口」约定，已完成：

- **入口**：`package.json` 项目配置新增「地图图片」tab（`MapImagesPanel`），三个槽位各有预览、上传、恢复默认：
  - 地区卡片封面 `thumb`（区域选择底部卡片）；
  - 进入城市背景 `loadingBackdrop`（城市载入画面）；
  - 区域浏览大图 `browseSellSheet`（区域详情/浏览图）。
- **依赖管理**：上传后的项目内相对路径写入 package.json 的地图配方配置 `images.{thumb,loadingBackdrop,browseSellSheet}`；后端 `map_recipe::validate` 只接受这三个键与项目内路径，构建时缺失文件直接报错。
- **上传流程**：与资产开发的菜单图标同一套组件与命令形态——`pickImageFile` 选图 → `code_flow: import-map-image {path, kind}` 归一化为 PNG（≤4096 px、≤32 MiB）写入固定项目路径 `assets/maps/images/{region-thumb,browse-sell-sheet,loading-backdrop}.png` → 返回路径写入配置；预览用 `code_flow: read-map-image` 读回 data URL。
- **构建行为**：`authored_artwork::replace` 只把根据地形生成的正交透视写进 `IsometricMap`；三个静态槽位有上传就写上传图，没有上传则保留配方默认风景图，**不会再把正交透视复制到卡片/背景槽位**（AGENTS 约定）。
- **验证**：`cargo check`；新增 `normalize_png` 单元测试；前端 `MapImagesPanel.test.ts`（上传写入 `images.thumb`、恢复默认清空）；地图编辑器与地图组件 21 个测试文件、63 项通过；`vue-tsc`、`eslint` 通过。无头构建 `22dc4caff417ae48…`：IsometricMap 为地形生成图，其余三个槽位为配方默认风景图（与生成图哈希不同），构建通过。
