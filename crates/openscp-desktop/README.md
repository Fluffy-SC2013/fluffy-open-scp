# OpenSCP 原生桌面工作台

Windows 开发入口使用 GPUI 0.2.2 与 wgpu 29，三维视口需要支持 DirectX 12 的设备。运行 `pnpm run dev:desktop` 打开概览，也可以在命令末尾传入地图项目路径、资源包、模型或图片。启动脚本沿用桌面数据库和构建目录的权限预检，遇到权限错误请按 `scripts/SQLITE-FROZEN.md` 处理。

## 原生入口

| 页面 | 已接入的操作 |
| --- | --- |
| 概览、活动记录 | 历史包及资源数、含 asset.lot.json 的项目数、失败任务、游戏日志、类型分布和压缩统计、渲染耗时，重新打开资源包 |
| 标题栏与侧栏 | Ctrl+K 搜索中英文页面、项目和最近打开的包，切换语言、主题、全屏与页签 |
| 复写检测 | 按目录顺序扫描，查看冲突链、生效包、读取失败和各包计数，按 TGI 或文件路径筛选 |
| 地图面板、Raster 绘制 | 从游戏目录打开包、导入高度图和贴图、新建画布，保留已有 Raster 的资源 ID，选择是否生成 mip 层级，另存为新包 |
| devtool | 查看已保存的游戏事件，打开不超过 32 MiB 的本地日志，筛选和复制原始行 |
| 文档、资源笔记 | 创建文件夹及 Markdown，编辑、预览、重命名和移动文档，按资源标识添加批注，编辑或删除笔记 |
| 资源包 | 扫描游戏数据目录，按类型及关键词检索，分页浏览字节、UTF-8、带 BOM 的 UTF-16 和属性，预览图片、RW4 纹理及 Raster 量化、合成和各通道，按哈希和名称筛选，在保持类型与数组长度的前提下修改多条属性、导出新包，统计扩展类型，按资源类型导出，打开 RW4 模型、贴图、地区 |
| 模组库 | 读取已安装清单，扫描目录，校验本地 scmod 文件和归档哈希 |
| 模组工作室、项目文件 | 创建十种现有项目、编辑资料、分组，打开项目树，按修订号读写项目文本 |
| 项目工作流 | 在项目文件页进入，拖动节点、缩放和平移，调整依赖与六个贴图输入槽，编辑嵌套字段，撤销、重做或按 Ctrl+S 保存。保存时检查项目和节点配置版本。地图图片页可分别裁剪地区封面、加载背景和游戏列表封面，保留自动生成的正交透视图 |
| 道路 | 进入道路项目的工作流后，新建或复制低、中、高密度道路，使用七套原版配方，编辑横断面、路灯、单位造价、临街建筑、桥隧与菜单。兼容旧单条道路，保存时写为系列格式 |
| 数值调整 | 在项目工作流输入完整 Property TGI，读取来源和原始值，修改参数或还原，刷新来源后保留已保存的调整 |
| 画面滤镜 | 配置来源与菜单包，浏览和重命名原版滤镜，创建自定义滤镜、切换基底，调整曝光、对比度等七个参数，导入图片并拖动滑块对照原图 |
| 地图资源 | 从地区地形包、存档目录或 EGB 快照读取城市栅格。选择城市和资源图层，使用羽化画笔、擦除、风向与整笔撤销重做，保存时校验来源指纹。也可用方向键和空格定位落笔 |
| Actions | 构建已保存的项目，检查阶段、原始错误和构建结果。已改动的文件与视图需要先保存 |
| 城市相机 | 读取相机来源，编辑缩放、裁剪、对焦等参数和动态模糊强度，保存至相机项目或独立导出 |
| 知识库、设置、反馈 | 读取原有三组双语文档，选择目录，切换语言和主题，通过 GitHub 设备授权提交公开议题 |
| 场景与地图 | 打开已有地图、图片、场景和模型，使用原生视口和工具栏 |

### 视口

- 选择已保存的地图项目 `package.json`，或单独导入正方形灰度图。使用抬高、降低、平整笔刷和三维旋转。编辑路线时在俯视图单击添加控制点，拖动调整位置。可切换路线、删除点或路线、设置平滑与贴地，撤销和重做与笔刷共用历史记录。显示的是控制折线，桥隧与平滑结果由原构建器处理。保存项目会烘焙地形并保留资源笔划、路线和项目配置。文件发生冲突时请先导出副本，再重新打开项目。
- 在资源包页面打开地区地形包，选择地区名称。视口读取 4096 × 4096 高度场和可用的 2048 × 2048 生态数据，可切换土壤、森林和地下水。源包只读，导出高度图为 16 位灰度 PNG。
- 用贴图入口打开彩色图片或单通道图像，按 RGBA 或单通道绘制，导出新 PNG。
- 打开 `asset.lot.json`，选择场景标记，拖动平面位置或微调 X、Y、Z，也可逐个选择重叠的标记。同目录有 package.json 的项目可以用 Ctrl+S 原子保存，检测到外部改动会拒绝覆盖。另存副本保留其他字段并更新编辑过的列族。RW4 模型按网格显示可解析的漫反射纹理和烘焙顶点颜色，缺少绑定或 UV 时回退到几何预览。此视图还没有覆盖完整的六槽着色、假内景或夜间窗灯。
- 模型用 W 切换精细与白模，右键旋转、中键平移。切换不重新解码模型或上传纹理。Windows 入口使用 GPUI 的 HWND 交换链，避免主窗口的顶层合成层遮住原生视口。
- 从建筑项目的项目文件打开 Lot 地面。用 B、E、I 绘制、擦除与取样，数字 1–4 切换材质通道。预览显示颜色遮罩，图集和立体描边在构建时应用。项目保存保留两份遮罩及原始引用，外部冲突时停止写入。
- 滚轮以鼠标为中心缩放。Ctrl+O 打开，Ctrl+Z 和 Ctrl+Y 撤销、重做，Ctrl+S 保存地图或导出资源。

## 架构与迁移边界

`openscp-app` 从原有 Rust 源码编译业务服务，原生调用借用 Rust 状态，共享打开的包和构建队列。旧宿主单独启用 `tauri_host`，保留其命令注册和运行环境。`openscp-project` 提供无窗口依赖的地图项目读写。耗时工作交给后台线程，编辑状态留在 Rust 进程。视口使用独立交换链，笔刷更新受影响的矩形，场景平移更新变动标记的顶点。切换其他页签时隐藏视口并保留 GPU 资源。

`crates/openscp-app/tests/catalog.rs` 核对旧宿主注册的命令与原生可调用 API。当前排除窗口启动、问候函数和五个旧开发工具命令。此检查不能代替逐页面验收。

`pnpm run dev:desktop:tauri` 保留完整工作台。原生端仍缺少完整的建筑行为图和材质渲染、道路和城市布局工具、资源与音视频的高级编辑和写回、部分分发和诊断流程。非 Windows 入口及正式打包仍使用旧宿主。完成这些流程及界面对照验收前，不移除旧入口。

## Windows 原生打包

使用 Python 3.10 或更高版本执行 `python scripts/package_native_desktop.py`，或运行 `pnpm run build:desktop`。默认使用 release 配置。开发版使用 `python scripts/package_native_desktop.py --profile dev`。脚本检查原生依赖树，读取 Cargo 本次构建返回的程序路径，从资源目录读取数据库、图集清单及每组五张贴图。压缩包在 `tmp/native-desktop-日期/` 下，附带 SHA-256 清单，写入完成后逐文件读回验证。

把完整 ZIP 解压到具有正常用户权限的独立目录，保留 `OpenSCP.exe` 与 `resources/` 的相对位置。不要将低完整性构建目录直接移动到安装目录。原生程序使用现有应用的数据目录。此压缩包用于原生工作台验收，旧宿主的安装包发布流程暂时保留。

## 回归检查

请在仓库根目录的 PowerShell 中执行。真实包只读，写入用的数据库、项目和输出位于项目 `tmp/` 中。隔离窗口检查仅在显式启用 `shell-smoke` 的调试构建中提供，不会启动游戏。

```powershell
$env:TEMP = (New-Item -ItemType Directory -Force "tmp/native-desktop-$(Get-Date -Format yyyyMMdd)").FullName
$env:TMP = $env:TEMP
$env:CARGO_TARGET_DIR = Join-Path $env:TEMP "target"
node --test scripts/desktop-store-preflight.test.mjs
cargo test --locked -p openscp-app -p openscp-project -p openscp-desktop
cargo tree --locked -p openscp-desktop --edges normal,build
```

有真实夹具和显卡的环境可继续执行以下检查。

```powershell
$source = "D:/ea-games/simcity_offline/HalfCoast-JointTest-20261129/SimCityData"
$env:OPENSCP_NATIVE_PROJECT = "D:/openscp/mods/旧金山地图测试"
$env:OPENSCP_DESKTOP_GRAPHICS = "$source/SimCity_Graphics.package"
$env:OPENSCP_TERRAIN_PACKAGE = "$source/SimCity_RegionTerrain0.package"
$env:OPENSCP_LANG = "zh-CN"
cargo test --locked -p openscp-app -p openscp-project -p openscp-desktop -- --include-ignored
cargo run --locked -p openscp-desktop --features shell-smoke -- --isolated-smoke
```

隔离窗口检查需要图形包同目录的 `SimCity_App.package`。检查完成后，请在新的终端中运行普通开发入口，以免沿用隔离测试的构建目录。
