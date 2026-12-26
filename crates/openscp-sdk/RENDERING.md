# 城市摄影与 Vulkan 渲染计划

## 49-EA 联合测试

直接从 48-EA 升级。先退出游戏、Dawn 和旧预览，运行 `D:/real-ea/49-EA-Vulkan/Start-49-EA.exe`，再由玩家从 Dawn 启动窗口模式的游戏。Windows 要求选择窗口时只选 SimCity。若主菜单异常卡住，退出并恢复，勿进城或保存。

* 启动器校验本机主程序、已登记的 48 或 49 运行库及相机包。它使用 49 配对的 Dawn、运行库和 Traffic64-49，保留现有 8K 地图设置和系统图形后端。车辆部分沿用 `f5a18a58` 的异步加减速及位置补算、行人同优先级处理和审计。运行 `Audit-49-EA.exe` 查看车辆记录。退出游戏、Dawn 和预览后运行 `Restore-48-EA.exe` 恢复 48 配对及相机 0.1.1，不会启动游戏。
* 轻景深相机 0.1.2 和默认 75% 的移轴半径一起启用。夜间在同一暂停机位按 Ctrl+F9 对比预览与游戏原图，观察路灯、窗灯、白墙和底栏。Ctrl+F10 仅切换外层虚化，Ctrl+左右箭头调强度，Ctrl+上下箭头移焦，Ctrl+F11 退出预览。关闭预览仍保留游戏相机和车辆优化。
* 根据周围八个采样点估计局部光源，提亮孤立亮点并添加小范围辉光。已经合成到画面里的浮动文字和反光也可能被增强。灯具、玻璃材质、阴影和场景曝光仍由游戏本身计算。窗口采集经过 D3D11 暂存和 CPU 复制，Vulkan 执行后处理与呈现，无 DXVK。此版本未接入 DLSS 或帧生成。
* 若要测试 HDR，先在目标显示器启用 Windows HDR，再打开联合入口。显示器处于 PQ/BT.2020、参考白和峰值有效、Vulkan 窗口支持扩展线性 sRGB 且浮点采集可用时，预览控制台显示 `HDR · scRGB FP16` 和参考白、峰值。否则使用带灯光增强的 SDR。程序不更改系统设置。采用 [Windows HDR 显示约定](https://learn.microsoft.com/en-us/windows/win32/direct3darticles/high-dynamic-range)、[参考白读数](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/ns-wingdi-displayconfig_sdr_white_level) 和 [浮点窗口采集](https://learn.microsoft.com/en-us/windows/apps/develop/media-authoring-processing/screen-capture)。高光由窗口图像重建，无法找回已剪裁细节，也没有游戏引擎原生 HDR10 输出。
* 本机离线检查覆盖了车辆双进程回放、版本切换与回退、相机唯一性、错误配对拒绝、FP16 采集、浮点和 SDR 着色器读回。SDR 合成图中，输入红通道均为 192 的灯点、墙面中心和边缘控件分别输出 231、199 和 192。最终交付文件在 658 × 414 和 807 × 510 两种合成窗口上均通过呈现和点击穿透检查。当前桌面未提供 HDR 浮点交换链。真实 HDR 显示效果、游戏操作和帧率需单独验收。

## 48-EA 轻景深

上一版实机截图显示 Vulkan 已在 RTX 5060 Laptop 上呈现 1350 × 864 和 1920 × 1080 的窗口画面。已核对本机运行库回执为 `system`，安装的摄影相机包 SHA-256 以 `6229e0f0` 开头，版本为 0.1.1。游戏的自动景深和窗口移轴均可能影响最终画面。截图无法区分两者对单栋楼的贡献。

关闭旧预览、游戏和 Dawn，运行 `D:/real-ea/48-EA-Lens-Soft/Start-48-EA-Soft.exe` 再从 Dawn 启动游戏。此入口升级摄影相机至 0.1.2，保留系统后端。新相机持续生效。退出后可用同目录 `Restore-Photo-011.exe` 恢复 0.1.1，再从原 Lens 入口启动可对比完整旧效果。

* `city_photo --soften PHOTO.scmod INSTALLED.package OUTPUT_DIR` 将焦距比例由 7.5%、5.5%、4% 调至 9%、6.6%、4.8%。中档距离 1000 时，清晰区间由 945–1055 扩展至 934–1066。过渡倍率不变。已核对两个 2064 字节 DBPF 只在三个浮点值内有差异，光照和备用相机内容不变。
* 预览默认虚化半径为旧版 75%，保留部分清晰输入。Ctrl+←/→ 每次调整 25 个百分点，范围 25% 至 100%。Ctrl+F10 可单独关闭外层虚化，Ctrl+F9 查看游戏自身的输出，仍含游戏内景深。窗口平移时复用已显示画面，控制台仅在尺寸或参数改变时更新。
* 下一步先在独立合成图上测量 D3D11 读回、Vulkan 上传和呈现等待的中位数及 P95，再验证同显卡共享纹理和同步。保留不同显卡的兼容路径。实机比较同一窗口、同一暂停机位和同一路径的平移延迟。完整原生场景仍需接入独立深度、运动向量和 UI。

## 48-EA 窗口画面预览

本机入口为 `D:/real-ea/48-EA-Vulkan-Lens/Start-48-EA-Lens.exe`。先退出游戏和 Dawn。由玩家打开此入口，它会校验本机 48-EA、在已有 INI 的 runtime 段写入 `backend=system`，然后打开预览和 Dawn。由玩家在 Dawn 启动游戏，使用窗口模式。若 Windows 显示窗口选择器，只选 SimCity。切回游戏并保持前台。若菜单载入异常，退出并恢复，勿进城或保存。

| 操作 | 效果 |
| --- | --- |
| Ctrl+F9 | 关闭预览显示原图，再按恢复。对照时保持同一机位。 |
| Ctrl+F10 | 切换移轴摄影与清晰调色。 |
| Ctrl+↑ / Ctrl+↓ | 上下移动焦带，每次移动画面高度的 5%。 |
| Ctrl+F11 | 退出预览，游戏继续运行。 |

后端选择在退出后保持有效。关闭 SimCity、Dawn 和预览，再运行同目录 `Restore-48-EA-Graphics.exe` 可恢复原来的自动后端选择，本机原先会加载 DXVK。两个入口仅接受基线 INI 或本次转换后的版本，遇到其他修改即停止。未替换 DLL、地图、存档、相机包或车辆组件。配置切换的独立测试在副本上完成。

### 已确认的接口

开发版静态代码 `docs/source-code/SimCity-dev-ida.c` 第 337584–337597 行创建并设置渲染器，280434 行是内部工厂。第 359445、359576 行在 RenderWare 直接创建 D3D9 和设备。第 375025 行 `RegisterDrawLayers` 注册脚本层和变体，1441283 行是 `cUIManager::DrawLayer`。这些是内部调用，未找到能给外部程序直接交付场景、深度和 UI 的插件入口。开发版行号不能当作发售版地址。[现用代理](../../probes/runtime/native_map_runtime/proxy.cpp) 的 system 分支跳过外部后端。后续完整 Vulkan 渲染仍需宿主提供真实场景帧。

[窗口预览](examples/lens/mod.rs) 从前台的 SimCity.exe 获取窗口，使用 Windows [CreateForWindow](https://learn.microsoft.com/en-us/windows/win32/api/windows.graphics.capture.interop/nf-windows-graphics-capture-interop-igraphicscaptureiteminterop-createforwindow) 或[系统选择器](https://learn.microsoft.com/en-us/windows/apps/develop/media-authoring-processing/screen-capture)。窗口失焦或预览关闭时释放取帧会话。无注入、无游戏进程内存访问、不保存画面。Windows 传入 D3D11 纹理，预览按客户区裁切，经 CPU 暂存上传给硬件 Vulkan。画面搬运可能增加延迟与开销。游戏底层仍走系统 D3D9。

着色器按画面位置做移轴、色调调整和焦内锐化，底部及边角渐隐。因为输入已经合成 UI，浮窗和部分文字可能受影响。无法据此改变玻璃材质、重算真实景深、接入 DLSS 或报告游戏帧率提升。

### 独立验证

用 `cargo run --locked -p openscp-sdk --features window-preview-test --example city_lens -- --check` 生成独立测试图，从 WinRT 合成对象经实际捕获池、D3D11 暂存、Vulkan 后处理到交换链读回。去掉测试特性并使用 `window-preview` 时只验证合成像素上传和显示。`--check-window` 单独验证跨进程测试窗口的自动选择。本机自动选择返回 `0x80070005`，系统选择器需用户操作，实机验收待确认。

## Vulkan 实时帧输入

[VulkanScene](src/native_render/vulkan_frame.rs) 在同一个设备上接收宿主提交的相机、场景增量、动态网格和 UI。SDK 不读取游戏进程。48-EA 的后端接口仍接收 D3D9 绘制，缺少直接提交这些资源的游戏端。此阶段验证的是 SDK 消费端。

1. 创建硬件 Vulkan 设备。用内存中的场景初始化反向深度的 `CityPass::upload_daylight` 和 `DaylightLook::TiltShift`。材质路径使用 `set_glass_mask(true)`，将同一个 `light_target` 传入 `set_lit_daylight` 和 `VulkanScene::new`。静态阴影准备完成后调用 `set_actor_meshes`。当前动态网格只使用几何着色，不写入建筑拾取层，不更新静态级联或 AO 体积。
2. 每帧使用 `VulkanFrame` 传入同一场景和基准 tick 的 SCP1 包，首包携带相机。投影采用 `reversed_matrix(aspect, 1., 50000.)`。视觉时间单独传入，暂停模拟时仍可推进水面与粒子。动态实例传 `None` 保留上一帧，空切片清除，最多 4096 个。相邻相同网格合并绘制，保留提交顺序。矩阵只上传首个至末个变化槽位的连续区间。
3. UI 使用同一设备上的 RGBA8 或 BGRA8 sRGB 直通 alpha 纹理，尺寸与最终输出一致。先对场景做 FXAA，在同一遍绘制中按输出像素读取并在线性空间混合 UI。动态分辨率下界面仍保持原尺寸。场景、相机、视觉时间和视图模式不变时，复用上次场景颜色。`hudless()` 提供界面合成前的 SDR 颜色，`depth()` 提供反向 D32F 深度。
4. 调用 `encode` 后在原队列提交本帧，再接收下一帧。输出使用单采样 sRGB 默认视图。内部尺寸、输出格式或场景代次改变时重建。检查 `FrameWork` 可区分场景重绘、变换上传字节数和每遍动态绘制次数。

无存档的[硬件像素测试](src/native_render/vulkan_frame/tests.rs)覆盖相机方向、无效输入重试、重复帧、同一 UI 纹理刷新、单像素边缘、半透明混合、模型移动和清空。运行 `cargo test --locked -p openscp-sdk --features native-render --lib native_render::vulkan_frame -- --include-ignored`。8K 地图的 `city_present --vulkan-8k --glass` 也走此入口，其静态场景未提供游戏 UI 或实时动态模型。

### 相机和刚体运动向量

需要运动向量时调用 [encode_with_motion](src/native_render/vulkan_frame/motion.rs)。动态网格列表与稳定身份列表按下标配对，身份在对象整个生命周期内保持不变。宿主复用槽位时需分配新的身份。保留上帧列表时传空身份切片。SCP1 场景实例使用已注册的实例键。每帧提交前检查身份个数和重复项，拒绝的帧不会推进历史。

`temporal_inputs()` 返回同一序号下无 UI 的 SDR 场景、反向深度、前后帧相机和 RG16F 运动向量。所有纹理均为内部分辨率。向量采用上一帧坐标减当前坐标，单位为像素，向右、向下为正。首帧、显式切镜或序号跳跃时清零，上一帧相机为空。普通 `encode` 和重建动态网格库会释放运动目标。宿主须在下一帧写入前消费纹理。

相机移动时先重投影，再用当前深度相等测试覆盖可见的移动刚体。相机静止时跳过全屏重投影，清零后只画变化的网格。新出现和更换网格的物体写零。硬件测试检查了实例重排、前景遮挡、相机与模型同时移动、静止帧、切镜与断帧。8K 地图的三个独立机位仅验证切镜重置与纹理尺寸。

目前只覆盖不透明刚体。粒子、波浪、透明混合和顶点形变缺少逐像素运动。单独调用 `encode_with_motion` 仍使用无抖动投影。

### 原生时域抗锯齿

宿主可选用 [encode_taa](src/native_render/vulkan_frame/motion.rs)，沿用相同的实例身份、相机和切镜约定。传入未抖动的相机。SDK 在连续帧上循环使用八个亚像素偏移，`temporal_inputs().raster_shift` 以内部像素表示当帧偏移，向右、向下为正。运动向量不含抖动。首帧、切镜、序号中断、全图与移轴互切、切换时域模式后，第一帧使用中心采样并丢弃历史。

[时域着色器](src/native_render/vulkan_frame/taa.wgsl) 在玻璃反射和曝光之后、景深之前累积线性 HDR 颜色。重投影时逐点校验前帧深度，按当前 3×3 邻域限制历史颜色。镜头、FXAA 和 UI 在累积后处理。两个镜头输入交替保存历史，静止相机复用向外扩展半像素的可见性列表。开启后每帧仍需重绘并增加一遍时域计算，默认关闭。未接入 DLAA、DLSS 或帧生成。

独立验证使用 `city_present --vulkan-8k --taa --check-present CITY.egb SimCityData`。三个机位各提交一帧重置及八帧采样。`--taa` 包含玻璃反射，可用 `--glass` 作对照。两者均以 1920 × 1080 渲染 8192 米地图。硬件测试另用交替细线、深度突变和已知运动检查历史权重与重置。此处不衡量 EA 游戏运行帧率。

## Vulkan 玻璃反射

新开发只使用硬件 Vulkan。SDK 的 [VulkanGlass](src/native_render/glass.rs) 直接接收宿主的 wgpu Vulkan 帧，不创建窗口、读取存档或调用 DXVK。48-EA 尚未提供这个输入。把 D3D9 后端切回系统库只会退出转译路径。

### 宿主接入

1. 同一设备提供单采样、同尺寸的二维 RGBA16F 线性场景色与 D32F 深度，均为单 mip 且允许采样。创建 `VulkanGlass::new`，换目标或改尺寸时重建。颜色 alpha 小于零表示窗户覆盖率的相反数。其余像素原样传递。宿主负责在建筑材质阶段标记玻璃，单张已合成的截图缺少必要信息。
2. 逐帧调用 `encode`，提供对应的 Z 向上对称透视矩阵、近远裁剪距离、正向或反向深度和朝向太阳的向量。同一实例在下一台相机写入前提交。反射沿深度重建的表面法线追踪近处物体，越界、深度断层和远处使用天空近似。按入射角混合双界面反射，夜间淡出。屏外建筑不参与追踪。
3. `output()` 返回 GPU 纹理视图，后续再合成粒子、雾、景深与界面。每帧只更新 80 字节参数，无需 CPU 读回。额外 FP16 目标在 1080p 约 15.8 MiB，在 4K 约 63.3 MiB。

SDK 自身的 `CityPass` 通过 `SavedBuildings::set_glass_mask(true)` 开启建筑通道，使用原窗户遮罩、镜面强度和表面朝向，保留假内景和自发光。法线预绘制复用反射输出，AO 收集完成后才覆盖。示例中的 `encode_city` 使用与当前日景一致的太阳方向并在反射后绘制粒子。游戏宿主可直接传入实时太阳方向。未改动 EA 游戏的材质包。

### 离线验证

用 `native-render` 构建示例。原生检查入口为 `city_present --vulkan-8k --glass --check-present CITY.egb SimCityData`。同机位比较用 `city_gpu --roads --glass --tilt-shift --shot KEYS.json vulkan CITY.egb MAP.package SimCityData NEW_DIR`，移除 `--glass` 获得对照。设备支持时，`glass_and_particles_gpu_ms` 单独记录反射与粒子，原有首轮几何计时不包含这两项。

RTX 5060 Laptop 上，8192 米地图、1920 × 1080 内部尺寸的四个固定机位分别测得反射与粒子 0.267、0.109、0.224、0.165 ms。离线还原有 57 个未解析单元，数据只用于核对渲染步骤。窗口呈现测试使用 938 × 484 表面。游戏帧率、实际幕墙、夜灯、内景和界面均待真实宿主验证。

## 已归档的 48-EA 实机摄影包 0.1.1

退出游戏和 Dawn，打开本机 `D:/real-ea/48-EA-Photo/`。此版本沿用已经启用 DXVK 的 48-EA。启动器只接受本机已核对的相机版本。Dawn 打开后由玩家启动游戏。

| 入口 | 持久变更 | 本次启动请求 |
| --- | --- | --- |
| Photo-48-EA.exe | 将相机包 0.1.0 升级至 0.1.1 | 各向异性过滤 16×，保留原同步设置 |
| Immediate-48-EA.exe | 同一摄影包 | 16×，额外请求 `d3d9.presentInterval = 0`，可能撕裂 |
| Restore-48-EA.exe | 恢复原始 0.1.0 SCMOD | 不启动游戏，后续走常规 Dawn 入口 |

本机发布包的 SHA-256 前缀分别为摄影 SCMOD `9d5b6a10b3296dcc`、摄影 DBPF `6229e0f085be2595`、原 SCMOD `0eb9c5470f8e27fd`、原 DBPF `9b92ea92a8028172`。完整分发摘要在交付目录的 SHA256SUMS.txt 中。两种画质入口共用一个安装身份。通过 SDK 安装事务和 Dawn 清单更新，回退时保留其他模组。用普通入口启动仍会读取已安装的相机。只有 DXVK 请求随启动进程退出而失效。[DXVK 环境配置](https://github.com/doitsujin/dxvk#configuration)和[采样器覆盖的兼容性限制](https://github.com/doitsujin/dxvk/blob/master/dxvk.conf)需要结合实际日志检查。

### 从已有相机导出

在仓库根目录使用 `cargo run --locked -p openscp-sdk --features distribution --example city_photo -- CAMERA.scmod INSTALLED.package SimCityData OUTPUT_DIR`。输入是同一 0.1.0 项目的发行包、已部署相机包和游戏数据目录。拒绝不匹配的来源和冲突的输出。只读原文件，输出供宿主安装的 SCMOD。源码见 [city_photo.rs](examples/city_photo.rs)。

### 主菜单和城市场景

开发版静态代码 `SimCity-dev-ida.c` 的 ShowLaunchUI 第 946480–946526 行显示，启动场景单独创建模型 `40002D00:F3B62650`，选择相机 `6B6E2DE8` 和光照状态 `54D5B0FB`。城市加载路径第 943074 行选择 `9E5A6813`。以下数值来自本机 App 和 Game 包的 PROP 继承链。时间驱动的配置通过第 1778024–1778055 行的经纬度字段识别。尚无特定建筑绘制时取样贴图的实机证据。

| 参数 | 菜单 | 城市昼夜配置 | 摄影试用 |
| --- | --- | --- | --- |
| 光照组 40200100 | 54D5B0FB → AC6F305B | FC1FB65E → 2C09938C | 仅改 FC1FB65E |
| 建筑反射 0FBDC914 | 096858E3 | DCA30895 | 096858E3 |
| 曝光 0D673B20 | 3.0 | 2.5 | 3.0 |
| 大气浑浊度 0C0F4A6D | 2.0 | 2.5 | 2.0 |
| 景深 | 手动，距离 400、半径 140、前后过渡 100 / 1000 | 已安装相机关闭，原版自动 | 自动，保留相机缩放与俯仰 |

两张反射图均为六面、每面 128 × 128、八级 mip。对最高分辨率的 RGB 字节按 0.2126、0.7152、0.0722 加权，菜单图中位数 25，城市图 115。这个指标只描述贴图编码值，最终玻璃亮度受材质和光照共同影响。特别检查暗玻璃是否仍有层次。保留城市的太阳方向、建筑资源、内景与夜灯控制。

`cTiltShiftInfo::Update` 第 967762–967918 行将地面采样距离乘以档位系数。负的近景比会改用固定的近焦边界。摄影包采用正比值，三档清晰半径分别是距离的 7.5%、5.5%、4%，半径下限分别是 6、4、3。中档对焦距离 1000 时清晰区间约 945–1055，近、远侧分别再过渡 165 和 275。原版游戏提供景深和光照通道。此次未新增全屏绘制或替换地表、树和水的着色器。

### 验证边界

- 隔离副本完成升级、重复启动与回退，清单和包已回读。原有运行库、DXVK、8K 配置没有变化。两组独立 x86 设备测试各完成 240 次呈现，分别记录 FIFO 和 IMMEDIATE。独立测试不能证明游戏帧率或游戏采样器实际生效。
- 先检查菜单。卡住时退出恢复，跳过进城和保存。菜单正常后，在同一暂停镜头对照曲面玻璃、远景楼群、树冠、岸线和道路标线。另看昼夜切换、窗灯、假内景、统计柱、图层及 UI 清晰度。原生昼夜光照和景深都需实际游戏确认。
- 当前游戏日志记录 1920 × 1200、FIFO，且无法确定显示刷新率。此警告不能单独解释卡顿。比较时固定屏幕组合、主屏、刷新率、分辨率、机位和模拟状态。记录实际渲染尺寸、呈现模式、帧时间中位数及 P95/P99。同步对照只改变呈现间隔。独立存档查看器不参与验收。

## 后续方向

社区截图提供目标，未提供可复现的同机基准或最新版程序。其 4K 60–115+ 帧描述和口述的 150 帧上限分别保留为待验证参考。分别报告游戏实际绘制帧、生成帧、送显帧和延迟。30、60、120 帧每秒对应每帧约 33.3、16.7、8.3 毫秒。先测稳定性，再判断峰值。

| 顺序 | 要做的工作 | 实机验证 |
| --- | --- | --- |
| 1 | 保留实际城市的场景、界面和完整材质。原生目标只用 Vulkan。分离几何提交、阴影、光照、后处理、排队及显示等待。使用宿主提供的设备信息校验显卡档位，按材质开启 16× 过滤。 | 比较同城 1080p、实际窗口分辨率和 4K。检查冷、热着色器缓存，旋转、缩放及双屏切换。 |
| 2 | 提供“原版增强”和“电影写实”两套预设。统一调节地表纹理尺度、树冠透光、岸线与水体反射、建筑粗糙度、玻璃掠射和夜间照明。目标 Ctrl+F10 在一秒内切换。 | 预热后切换不重载城市，不影响 UI 与数据层。检查远景路灯、磁悬浮光轨，以及磁悬浮和空中连廊在午夜 0 点按时熄灯。 |
| 3 | 阴影采用稳定的三级联、投影对齐、级间融合和动态物体更新。最高档尝试 8192² 深度图和输出分辨率接触阴影，4K 下核对遮挡边界。 | 单张 8192² D32 约 256 MiB，三张约 768 MiB，先测显存和耗时。对照 2K、4K 档。检查镜头移动、旋转风机、飞机投影和建筑编辑白模。 |
| 4 | 在海岸、高山、沙漠、温带按太阳高度驱动物理天空。预留约三小时的连续晨昏过渡、月光、体积云与渐隐云影。云、水使用独立视觉时钟。 | 检查整点跳变、夜间闪烁、暂停时云水缓动和高速昼夜切换。保持游戏时间与存档不变。 |
| 5 | 原生 Vulkan 使用线性高动态范围场景色，单独合成 UI，提供 SDR 和 10-bit HDR10 输出。先打通深度、曝光、抖动、前后帧矩阵和覆盖动态物体的运动向量，再接 DLAA、DLSS 超分、Reflex 与可选帧生成。 | 验证显示器、交换链色彩空间、HDR 元数据与 SDR 回退。检查细窗、远路、玻璃、车辆、粒子、菜单和快速切镜。无可用特性时保留原生分辨率与兼容抗锯齿。 |

SDK 的 CameraMotion 负责相机重投影，VulkanScene 另行处理刚体。当前 EA x86 缺少游戏端实时场景提交。帧生成仍需宿主实际接入，不能根据配置开关判断生效。按 [NVIDIA DLSS 指南](https://github.com/NVIDIA-RTX/Streamline/blob/main/docs/ProgrammingGuideDLSS.md) 和 [Frame Generation 指南](https://github.com/NVIDIA-RTX/Streamline/blob/main/docs/ProgrammingGuideDLSS_G.md) 核对设备特性、资源生命周期、UI、Reflex 与呈现要求。上表均为后续目标。
