# OpenSCP 原生桌面工作台

Windows 开发入口使用 GPUI 0.2.2 与 wgpu 29，三维视口需要支持 DirectX 12 的设备。运行 `pnpm run dev:desktop` 打开概览，也可以在命令末尾传入地图项目路径、资源包、模型或图片。启动脚本沿用桌面数据库和构建目录的权限预检，遇到权限错误请按 `scripts/SQLITE-FROZEN.md` 处理。

## 原生入口

| 页面 | 已接入的操作 |
| --- | --- |
| 概览、活动记录 | 历史包及资源数、含 asset.lot.json 的项目数、失败任务、游戏日志、类型分布和压缩统计、渲染耗时，重新打开资源包 |
| 标题栏与侧栏 | Ctrl+K 搜索中英文页面、项目和最近打开的包，切换语言、主题、全屏与页签 |
| 地图面板、Raster 绘制 | 从游戏目录打开包、导入高度图和贴图、新建画布，保留已有 Raster 的资源 ID，选择是否生成 mip 层级，另存为新包 |
| devtool | 查看已保存的游戏事件，打开不超过 32 MiB 的本地日志，筛选和复制原始行 |
| 文档工作区 | 右键空白区域或文件夹新建文档。右键文件或目录可重命名、移动。支持多标签草稿、Markdown 格式工具栏、代码高亮、折叠和复制 |
| 笔记工作区 | 按资源标识添加批注，编辑或删除笔记 |
| 资源包 | 扫描游戏数据目录，按类型及关键词检索，分页浏览字节、UTF-8、带 BOM 的 UTF-16 和属性，预览图片、RW4 纹理及 Raster 量化、合成和各通道，按哈希和名称筛选，在保持类型与数组长度的前提下修改多条属性、导出新包，统计扩展类型，按资源类型导出，打开 RW4 模型、贴图、地区 |
| 模组库 | 扫描清单，多选或拖入 scmod，校验来源及哈希，编辑分发信息、头像和画廊，从旧包导出归档，确认安装前复核目标和内容 |
| 模组工作室、项目文件 | 可新建建筑与资产、画面滤镜、摄像机、创建新地图（全图扩展）、修改地图资源和道路项目。已有其他类型的项目保留原清单。可编辑资料、分组，查看配置检查和项目树，按修订号读写项目文本 |
| 项目工作流 | 在项目文件页进入，拖动节点、缩放和平移，调整依赖与六个贴图输入槽，编辑嵌套字段，撤销、重做或按 Ctrl+S 保存。保存时检查项目和节点配置版本。地图图片页可分别裁剪地区封面、加载背景和游戏列表封面，保留自动生成的正交透视图 |
| 道路 | 进入道路项目的工作流后，新建或复制低、中、高密度道路，使用七套原版配方，编辑横断面、路灯、单位造价、临街建筑、桥隧与菜单。兼容旧单条道路，保存时写为系列格式 |
| 数值调整 | 在项目工作流输入完整 Property TGI，读取来源和原始值，修改参数或还原，刷新来源后保留已保存的调整 |
| 画面滤镜 | 配置来源与菜单包，浏览和重命名原版滤镜，创建自定义滤镜、切换基底，调整曝光、对比度等七个参数，导入图片并拖动滑块对照原图 |
| 地图资源 | 从地区地形包、存档目录或 EGB 快照读取城市栅格。选择城市和资源图层，使用羽化画笔、擦除、风向与整笔撤销重做，保存时校验来源指纹。也可用方向键和空格定位落笔 |
| Actions | 从首页或项目页构建已保存的项目，展开阶段查看原始错误和耗时，定位发行包和原生构建产物。已改动的文件与视图需要先保存 |
| 城市相机 | 读取相机来源，编辑缩放、裁剪、对焦等参数和动态模糊强度，保存至相机项目或独立导出 |
| 知识库、设置、反馈 | 读取原有三组双语文档，选择目录，切换语言和主题，通过 GitHub 设备授权提交公开议题 |
| 建筑与地图 | 登记原版建筑变体，编辑场景、Lot 地面、地图城市布局和封面，打开图片、地区和模型 |
| 音频与视频 | 按 Wwise 条目预览、导出与替换，另存新包后回读校验，VP6 提供无声画面预览 |

### 源文件解析操作引导

进入「源文件解析」，点击目录工具栏最右端、「刷新」右边的「示教」。跟随高亮依次打开 App、Graphics 和 DLC0，再点击 Property File 页签，选择任意一条「资产单元」（Unit）。查看右侧详情，切到「预览」，点击「资产预览器」打开三维模型。也可以用卡片上的按钮执行当前操作。上一步只回看，不会关闭已经打开的包。按 Esc 或点 × 退出。

默认步骤见 [package-unit.json](assets/tours/package-unit.json)。要调整当前机器的引导，将该文件复制到 `%LOCALAPPDATA%\com.fluffy.openscp\tours\package-unit.json`，保存为 UTF-8，重新点击「示教」即可加载。移除覆盖文件会恢复内置流程。配置错误会显示应用内提示。

每个 `steps` 条目都需要 `target`、`title` 和 `body`。后两者各含 `zh-CN` 和 `en-US`。可选的 `placement` 为 `top`、`bottom`（默认）、`left` 或 `right`，空间不足时自动换边。可用 `image` 指定与覆盖文件同目录的 PNG 或 JPEG 文件名。

| `target.kind` | 参数及定位方式 |
| --- | --- |
| `package` | `file` 为包文件名，例如 `SimCity_DLC0.package`。从文件树或已打开的页签定位，可连续配置多个包。 |
| `propertyTab` | 在最后一个包中按类型 ID `00B1B104` 定位 Property。 |
| `propertyRow` | 按 `semantic` 定位当前页第一条匹配的属性，例如 `unit`。点击其他相同语义的行也可继续。 |
| `details` | 指向所选资源的详情面板。 |
| `preview` | 指向右侧「预览」页签，读取属性后继续。 |
| `assetViewer` | 指向「资产预览器」按钮，成功打开三维视图后结束。仅用于支持资产预览的属性，须在 `preview` 之后作为最后一步。 |

其他页面接入时复用 [tour.rs](src/ui/tour.rs) 的 `Tour<T>`、`Anchor::mark` 和 `overlay`，按 [guide.rs](src/ui/packages/guide.rs) 的方式实现页面目标与操作回调。JSON 只能选择已接入的目标，不能执行脚本。

### 地图预览示教

在地图面板顶部，点击「重新加载」右侧的「示教」。展开「选择区域」并选择「泰坦峽谷（16）」，再点「渲染」。也可以用卡片上的「下一步」直接选择区域。渲染成功后示教自动结束，失败时可以重试。按 Esc 或点 × 可退出。

默认配置见 [map-preview.json](assets/tours/map-preview.json)。本机覆盖文件为 `%LOCALAPPDATA%\com.fluffy.openscp\tours\map-preview.json`，每次点击「示教」时重新读取。第一步 `region` 通过地形包文件名 `package` 和八位十六进制区域组 ID `group` 定位菜单项，第二步 `render` 调用地图面板的渲染操作。换区域时同步更新两种语言的提示。

### 视口

- 选择已有地图项目的 `package.json` 或导入正方形灰度图。可在当前视角抬高、降低、平滑和找平。按 I 后单击锁定海拔，多笔沿用这个高度，选择解除可恢复每笔取样。区域平整在拖动中显示轨迹，松开后按原算法计算选区，多次拖动合并为一次撤销。更改参数或选择开始新区域会结束这一组。
- 编辑路线时在俯视图添加或拖动控制点。可切换路线、删除点或路线、设置平滑与贴地，撤销和重做与笔刷共用历史记录。显示的是控制折线，桥隧与平滑结果由原构建器处理。保存项目会烘焙地形并保留资源笔划、路线和项目配置。文件发生冲突时请先导出副本，再重新打开项目。
- 在资源包页面打开地区地形包，选择地区名称。视口读取 4096 × 4096 高度场和可用的 2048 × 2048 生态数据，可切换土壤、森林和地下水。源包只读，导出高度图为 16 位灰度 PNG。
- 用贴图入口打开彩色图片或单通道图像，按 RGBA 或单通道绘制，导出新 PNG。
- 打开建筑场景文件，使用已配置的游戏数据目录加载原版主楼、Lot 地面、车辆和树木。可分别切换主楼、地面、摆件模型和标记。无法解析的对象保留可编辑标记。选择对象后可定位、拖动、旋转和缩放，单击 X、Y、Z 输入米数，Enter 确认，Esc 取消。路径点只支持位置调整。Ctrl+S 按项目版本保存，外部修改会阻止覆盖。
- W 切换白模与精细显示，右键旋转、中键平移，F 复位。原版 RW4 按实际绑定使用六槽材质、漫反射或顶点颜色。可调节时段与供电。具备高度数据的材质默认启用近景浮雕，缺少必要资源时回退到几何预览。切换白模、光照与相机不会重新解码模型或上传纹理。支持四倍多重采样的独立显卡会在场景和模型上启用抗锯齿，地形和二维绘制仍使用单采样。场景地面随时段调整亮度，单独绘制遮罩时保持原色。Shift+F12 收起侧栏和工具面板，Esc 恢复。
- 从项目文件打开 Lot 地面。B、E、I 分别绘制、擦除和取样，数字 1–4 切换材质通道。使用图集显示地面纹理与边缘，素材缺失时以颜色区分通道。支持从原版地面读取遮罩，保存保留两份遮罩和原始引用。
- 滚轮以鼠标为中心缩放。Ctrl+O 打开，Ctrl+Z 和 Ctrl+Y 撤销、重做，Ctrl+S 保存地图或导出资源。Ctrl+K 搜索，Ctrl+Tab 切换页签，Ctrl+W 关闭当前页签。

## 架构与迁移边界

`openscp-app` 从原有 Rust 源码编译业务服务，原生调用借用 Rust 状态，共享打开的包和构建队列。旧宿主单独启用 `tauri_host`，保留其命令注册和运行环境。`openscp-project` 提供无窗口依赖的地图项目读写。耗时工作交给后台线程，编辑状态留在 Rust 进程。视口使用独立交换链，笔刷更新受影响的矩形，场景平移更新变动标记的顶点。切换其他页签时隐藏视口并保留 GPU 资源。

`crates/openscp-app/tests/catalog.rs` 核对旧宿主注册的命令与原生可调用 API。当前排除窗口启动、问候函数和五个旧开发工具命令。此检查不能代替逐页面验收。

`pnpm run dev:desktop:tauri` 保留旧工作台。完整建筑行为图、动画与特效、贴花、更多第三方摆件来源、视频音轨与编辑写回、部分诊断和宿主设置仍需迁移或逐项对照。原生预览不代表游戏运行期验收。非 Windows 入口及正式安装包仍依赖旧宿主。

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
cargo run --locked -p openscp-desktop --features shell-smoke -- --isolated-smoke
if ($LASTEXITCODE) { throw "Window regression failed" }
$fixture = Get-ChildItem -Path "tmp/shell-smoke-*/mods/Native variant/asset.lot.json" |
  Sort-Object LastWriteTime -Descending | Select-Object -First 1
if (!$fixture) { throw "Missing isolated scene fixture" }
$env:OPENSCP_VARIANT_SCENE = $fixture.FullName
cargo test --locked -p openscp-app -p openscp-project -p openscp-desktop -- --include-ignored --test-threads=1
```

需要留存日景、夜景、停电与白模对照时，在最后一条 GPU 测试命令之前设置 `$env:OPENSCP_SCENE_REVIEW = "1"`。渲染回读的 PNG 存在项目下的 `tmp/native-editor-进程号-scene-review/`。

隔离窗口检查需要图形包同目录的 `SimCity_App.package`。检查完成后，请在新的终端中运行普通开发入口，以免沿用隔离测试的构建目录。
