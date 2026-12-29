# OpenSCP 原生桌面编辑器

这个分支的 Windows 开发入口使用 GPUI 0.2.2 和 wgpu 29。需要支持 DirectX 12 的设备。用 `pnpm run dev:desktop` 启动，可在命令末尾传入项目路径或文件名。已有 Rust 构建环境的用户也可以直接运行以下命令。

```powershell
$env:TEMP = (New-Item -ItemType Directory -Force "tmp/native-desktop-$(Get-Date -Format yyyyMMdd)").FullName
$env:TMP = $env:TEMP
cargo run --locked -p openscp-desktop -- "D:/openscp/mods/旧金山地图测试/package.json"
```

## 现在可以做什么

* 选择已保存的地图项目 `package.json`，或单独导入正方形灰度图。使用抬高、降低、平整笔刷和三维旋转。保存项目会烘焙地形，保留资源笔划、路线和项目配置。文件发生冲突时请先导出副本，再重新打开项目。
* 用贴图入口打开彩色图片或单通道图像，按 RGBA 或单通道绘制。导出到新 PNG。单独打开的高度图以 16 位灰度 PNG 导出。
* 打开 `.package`，滚动资源索引，选择可解析的 RW4 模型、纹理或原始 BGRA 栅格图。包只读。模型使用带光照的几何预览。
* 打开 `asset.lot.json`，选择场景标记，拖动平面位置或微调 Z。导出新 JSON 时保留其他字段并更新编辑过的列族。场景标记不代表最终模型和材质。
* 滚轮以鼠标为中心缩放。Ctrl+O 打开，Ctrl+Z 和 Ctrl+Y 撤销、重做，Ctrl+S 保存地图或导出资源。右上角可切换中英文。

## 架构与边界

`openscp-project` 提供无窗口依赖的地图项目读写。旧宿主仍编译同一套源码，以保留依赖宿主的测试和现有编译器行为。加载项目与写文件使用后台任务，编辑状态留在 Rust 进程。GPU 资源按文档分配，拖动相机更新变换，笔刷更新受影响的矩形，场景平移更新变动标记的顶点。Windows 子窗口拥有独立交换链，GPUI 处理输入和面板。

`pnpm run dev:desktop:tauri` 仍可使用完整工作台。道路和城市布局、建筑材质和行为、Actions、资源写回、设置与分发等流程仍在旧宿主。非 Windows 开发入口和正式发布流程保持原状。此版本尚未验证与原编辑器的帧率、冷启动及最终渲染效果对比。

## 检查

```powershell
cargo test --locked -p openscp-project -p openscp-desktop
cargo tree --locked -p openscp-desktop --edges normal
```

需要真实包和显卡的测试使用以下环境变量。项目测试先复制输入文件，所有写操作都在仓库的 `tmp/` 下进行。

```powershell
$env:OPENSCP_NATIVE_PROJECT = "D:/openscp/mods/旧金山地图测试"
$env:OPENSCP_DESKTOP_GRAPHICS = "D:/ea-games/simcity_offline/HalfCoast-JointTest-20261129/SimCityData/SimCity_Graphics.package"
cargo test --locked -p openscp-project -p openscp-desktop -- --include-ignored
```
