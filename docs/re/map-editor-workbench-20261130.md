# Mod Studio 地图工作台与 package.json 表单（2026-11-30）

## 入口与组件边界

新建 `mod_type: map` 项目进入 Develop，或打开当前 half-coast 配方项目，使用 `MapProjectWorkbench`。已注册的 original / generated / whole-region 旧工作流继续保留旧入口，不把旧源地图冒充成半水湾默认草稿；路由回归覆盖这几种情况。新建项目第一次打开时按既有工作流初始化，保留之前的清单元数据。

- 左栏复用 `AssetSourceTree`，点击 package.json 打开配置详情；地图图片通过已有安全图片读取接口预览，schema 文件为只读代码预览。
- 中间完整复用 `MapViewer3D`，不保留资产蓝图区。新编辑器保持相机视角，地图变化后不重置观察位置；原查看器不传新属性时保持旧行为。
- 右侧为组件树、地图尺寸、CityBox、笔刷库。组件树列出城市框、道路/铁路/水路/航线和生态资源；图层开关使用共享 Switch。
- 仅选中笔刷后才显示笔刷属性，半径为米、浓度显示百分比并保存原生值。城市和路线选中后可在检查器编辑其属性；没有选择时不保留空的下半栏。
- `MapPackageProjectForm` 复用 `ProjectConfigTabs` 导航和原有详情布局；概览、基础配置、地形生成、尺寸、CityBox、词条与图片、依赖与资源、高级 JSON 各自成页。概览使用实际字段摘要，高级 JSON 为只读快照。
- `useMapProject` 负责异步项目、保存与预览；`mapProject.ts` 定义数据契约和纯编辑函数；各字段组件按 props / emits 和 v-model 更新同一份草稿。

全部新增界面文本位于 `src/locales/map-editor.ts`，同时维护 zh-CN / en-US。页签支持键盘方向键和 Home/End；表单使用 FSelect / Switch，未新增原生 select 或 checkbox。

## 保存与预览

后端 `mod_flow_map_editor.rs` 增加 map-editor-open / save / preview / import 处理。编辑文档按内容哈希写入 `schemas/map/editor-<hash>.json`，package.json 的 map_editor 指针是原子提交点。保存校验项目 revision，元数据、配方及 seed 同步保存；灰度图复制为项目内内容寻址资源并写入 dependencies。文档和灰度图均进入 IM 指纹，防止旧计划继续构建。

512² 预览通过 Rust 生成，数据与现有 3D 查看器契约一致。半水湾、灰度图和噪声三种生成方式都**只定义地形**，不带任何资源（含土壤、地下水、森林）；所有资源一律来自资源生成层与笔刷，草地量按游戏规则 √(土壤×地下水) 由这两者共同决定。正式构建仍走已验证的半水湾配方，与预览的资源模型无关。新增路线一律以空点位创建，控制点全部由作者在地形上点出；半水湾默认草稿中的路线是配方自带网络，属于配方内容而非编辑器预设。地图的**唯一硬性要求是至少一条高速公路**：无高速的草稿在保存、预览与构建时均被拒绝（`mapEditor.highwayRequired`），水面与资源从不作为要求。撤销上一笔会重新生成预览。

默认半水湾配置保存后仍可构建已验证包；超出已验证配方的尺寸、CityBox、地形/资源笔刷或路线编辑先保存为草稿，Actions 显式阻止原生写包并保留原始诊断，不会忽略编辑后改用旧地图。沙漠继续暂缓。

## 验证证据

- `tmp/map-editor-acceptance/ui-regression-acceptance.log`：9 文件 / 24 项通过，覆盖新地图交互、package.json 表单、资产/道路/资源工作台兼容及旧地图路由。
- TypeScript 与新增/受影响文件 ESLint 检查通过；`git diff --check` 通过。
- Rust 编辑文档保存回读、灰度图导入/依赖、预览与失败路径 2 项通过；mod_flow 23 通过，队列 3 通过。
- 显式启用 `saved_editor_baseline_builds_identical_and_blocks_unverified_strokes`：新编辑器默认文档保存 → 正式 Actions 构建，SHA-256 仍为 `b4006bba97f5b26e34b072e91ed68b8156670e2ff8fedf19429923cc203fccc1`；随后加入抬升笔刷，构建被明确阻止且原始错误保留。
- 浏览器视觉检查使用 Rust 测试实际生成的 preview-fixture.json，检查 1554×1000 与 1100×760、中英文切换、笔刷属性和配置页，零 pageerror。截图在 `tmp/map-editor-acceptance/editor-overview.png`、`editor-forest.png`、`package-overview.png`、`package-generation.png` 等。浏览器截图的 IPC 为测试夹具，不冒充桌面完整验收。
- 桌面完整启动使用项目规定的 `npm run dev:desktop`：预检通过后清理本地 workspace 构建、保留第三方依赖、重建 Rust 并用 Vite --force 启动。未修改 SQLite 位置、迁移或权限策略。
- 原生桌面正常入口实际验收：新建 `地图编辑器验收-20261130`（项目 25，`D:/openscp/mods/地图编辑器验收-20261130`），进入 Develop 加载真实 Rust 预览；点击文件树 package.json 打开地图专用配置页，右侧组件栏收起，表单占满剩余宽度。修改描述、保存、刷新后重新打开概览，确认描述回读；返回场景恢复组件树，选中森林后出现半径和浓度属性。保留独立测试项目供复核，没有修改既有项目。
- 最终配置布局调整后 `config-layout-regression.log`：4 文件 / 13 项通过，覆盖地图表单进出、共享布局、资产配置和新旧地图路由；相关 ESLint、TypeScript 检查通过。

本轮未修改或部署任何游戏包，也未启动 SimCity。
