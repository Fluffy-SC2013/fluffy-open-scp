# 源文件解析的预览范围

按 [旧版类型表](../../src/lib/resource-types.ts)、[数据分派](../../src/api/data-source.ts) 和 [预览组件目录](../../src/pages/packages/components/preview) 统计。有 **26 个显式资源类型 ID**，分派到 **11 类专用预览**。另有文本探测和通用 Hex。目录内 **23 个 Vue 文件** 包含 1 个分派器、11 个主预览、10 个内嵌组件和 1 个 Hex 组件。类型 ID、组件数和属性子类型分别计数。

## 主预览

原生入口是 [deck.rs](src/ui/packages/deck.rs) 的 `kind` 和 [inspect.rs](src/ui/packages/inspect.rs) 的 `package_detail`。下表路径相对 `src/ui/`，省略扩展名。组件映射只说明入口及其职责，实际验证见下文。

| 旧组件 | 类型与十六进制 ID | 原生实现与检查点 |
|---|---|---|
| TextPreview | ER2 08068AEC、JS 67771F5C、CSS 2C978DB6、HTML DD6233D6、JSON 0A98EAF0、INI 024A0E52 | packages/source、packages/source_stream，行号、着色、查找、选择、复制与分段加载 |
| TextPreview 的着色器分支 | Shader 0469A3F7 | packages/shader 按组读取材质表（40212000/10）、HLSL 片段（40212002/12）、着色器索引（40212004/14）、RenderScript 符号（40212005/15）。packages/source_hlsl 提供片段高亮。保留原始 Hex 和导出 |
| ImagePreview | PNG 2F7D0004、JPEG 3F8662EA、GIF 2F7D0007、TGA 2F7D0006、光标 02393756、灰度 8 位 03E421EC、32 位 03E421ED、16 位 03E421F0 | resource_preview，尺寸、缩放、旋转、复位、GIF 帧与延时 |
| RasterPreview | Raster 2F4E681C | resource_preview，通道切换、保持当前缩放、复用解码结果 |
| PropertyPreview | Property 00B1B104 | packages/properties，属性表、语义分派、模型 LOD、资产预览器 |
| Rw4Preview | RW4 2F4E681B | packages/sections、packages/model，节列表、网格、纹理、原始字节、可用导出项 |
| ErzPreview | ERZ 08068AEB | packages/deck，布局版本、旧布局提示、八项统计、前 64 条常量与字符串 |
| EcoGamePreview | 状态数据 08068AED、状态表 08068AEE | packages/deck，解压大小、版本、十六进制环境与原始字段、部分解析提示 |
| EffectDirectory | 特效目录 EA5118B0 | packages/effect，搜索、详情、粒子视图、播放与暂停 |
| FontPreview | TTF 276CA4B9 | packages/font，字体轮廓和中英文样例，不安装系统字体 |
| AudioPreview | 音频 0D9E5710、Wwise Bank 0A4D8D09 | media、media_player、media_write，内嵌与外部音源、筛选、定位、试听及导出 |
| VideoPreview | EA VP60 376840D7 | media、media_player、media_video，原帧率连续解码、画面点击、播放暂停、时间轴、静音与音轨状态 |

## 二级及三级组件

| 旧组件 | 原生入口 | 关联功能 |
|---|---|---|
| ResourcePreview、HexPreview | packages/deck、packages/inspect | 当前选择、读取代次、预览与分页 Hex。通用图、Raster、ERZ 和 EcoGame 解码失败时尝试显示原始字节 |
| SemanticCard | packages/semantic_card、packages/rows | 提醒、模拟动作、车辆、地图图层、道路、菜单、资源定义和站点。缺语义标签时按 Group 低 16 位查 21 个属性子类型 |
| SceneEntryPreview、ActorAppearancePreview、ActorModelPreview、ActorVisualViewport | packages/actors、packages/model、actor_model_preview 服务 | 站点演员、模板解析、外观、人体与头部骨骼、模型预览及关闭时释放。没有演员引用时不创建虚构人物 |
| TransportDescription、MeshPreview | packages/vehicle_card、packages/model | 车辆描述、模型切换、网格视口、方位角和仰角 |
| RoadAppearancePreview | packages/road、studio_tools/region/assets、sc-properties 的 map_assets | 道路、支撑模型及六槽贴图、地面深度和未解析组件 |
| DecalDictionaryGallery、DecalImageViewerSheet | packages/decal、resource_preview | 图库、搜索、分批取图、大图、上一个、下一个与关闭 |

目录外还关联资产预览器、模型导出和批注。原生实现分布在 `packages/asset`、`packages/asset_scene`、`packages/building_motion`、`packages/slots`、`packages/exports` 和 `packages/notes`。源文件解析仅供查看，允许复制和导出，属性编辑、替换音源、创建或修改批注不属于此入口。独立笔记工作区和项目作者工具继续独立运行。

## 回归边界

- 类型分派由 `type_routing_and_exports_match_the_service` 检查。每个 ID 有入口不代表每个包的每条资源均可成功解码。压缩数据仍受解压上限保护。
- 离屏交互覆盖只读与 Hex、代码查找和选择、Raster 通道、贴花图库、滑条、播放器、演员和模型操作。DX12 对照覆盖真实桥柱材质、人物动画、资产图层、车辆、建筑和导出。
- 视频以 Maxis_Intro 的顺序解码和关键帧定位逐像素比较。音频核查到解码输出，不使用扬声器。视频工具依赖 FFmpeg，音频解码依赖 vgmstream，Windows 播放使用 MCI。
- 离屏测试不能衡量桌面实际呈现帧率、听感或物理设备上的音画同步，也不包含启动游戏。
