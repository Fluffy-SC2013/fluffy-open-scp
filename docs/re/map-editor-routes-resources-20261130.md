# 地图编辑器航路、道路贴图与资源笔刷

## 渲染边界

- `map-editor-routes.ts` 直接复用 Property Viewer 的 `buildPathLine` / `buildUnitObject(pathPoint)`，使用同款青色路径线、球形路径点。每条路线分组，世界坐标只转换一次，不跨航路连接。
- 高速公路和铁路使用半水湾已验证的原生 PathEntry `017A430A` / `7B7A0394`，经既有 `createNativeRoads` 构建 ribbon 和模型挤出。宽度、UV、重复周期、贴图来自原版 Game / Graphics / App / EP1；未重写既有道路渲染器。
- `map-editor-assets` 是只读资源解析入口。优先读取项目配方 sources，否则使用当前编辑器资源目录；贴图独立加载，不因每笔编辑重复解析。缺少资源时保留规划点并提示缺失。
- 普通道路尚未选择原生 PathEntry，仍显示规划路径点，不冒用高速贴图。该项不是任意道路种类的完整编辑器。

## 资源文档

原有森林、地下水、煤、矿、油之外，增加土壤、风向、风力强度、辐射和地面污染。风向沿用资源工作台的城市级方向契约：点击 CityBox，记录 0–359 度，预览为风向箭头。风力强度是单独的栅格浓度字段 `5B9DB0F3`；不把方向角当作浓度。土壤 `28F896A4`、辐射 `1D716F2E`、地面污染 `F69DF1C6` 使用对应状态栅格，土壤也更新地表生态 PNG。

新增内容保存到现有编辑文档；版本仍兼容旧文档。自定义笔刷原生写包仍受上一轮闸门约束，不能以预览和保存通过代替游戏包验收。沙漠继续暂缓。

## 验证

- `routes-tests.log`：5 文件 / 17 项通过，覆盖原生道路、路径点、资源工作台、风向参数及保存、中英切换。
- `routes-extra-tests.log`：4 文件 / 7 项通过，覆盖资源文件缺失回退、相同源不重复加载、地图坐标与原有地形笔刷；其中路径渲染 2 项与上组重复。
- `routes-native-tests.log`：3 项通过，覆盖编辑文档保存回读、灰度图、全部新增栅格、风向预览与无效参数。
- 最终重编译后 `routes-native-final-tests.log`：3 项通过；显式启用 `original_highway_and_rail_appearances_resolve`，读取实际原版包，`routes-native-appearance.log` 1 项通过。另有直接调用同一 Rust 模块的只读探针 `appearance-probe.log`，两种入口都解析成功。
- `routes-typecheck-complete.log` 和受影响文件 ESLint 通过。修复路径覆盖层被透明水面后续绘制覆盖的问题，`routes-overlay-final-tests.log` 2 项通过。
- 浏览器使用实际 Rust 预览与原版贴图解析结果作为 IPC 夹具，视觉复核 `routes-textured.png`、`routes-wind.png`、`routes-wind-en.png`，`routes-visual-complete.log` 无 pageerror。此项属于编辑器预览检查，不冒充游戏内操作或桌面完整链路验收。
- 静态检查与实物资源解析记录在 `tmp/map-editor-acceptance/routes-*`，与游戏运行验收分开。

未部署游戏包，未启动 SimCity。
