# SimCity 图片滤镜：资源、扩展与可视化创作研究

日期：2026-12-05。范围：用户截图中的设置 → 图形 → 滤镜。只读原版资源和可执行文件；未启动游戏，未修改游戏目录、已安装 package 或 OpenSCP 产品代码。

## 结论与证据边界

原版滤镜有明确的数据入口，支持制作新的颜色风格。正式编辑器可以用曝光、对比度、饱和度、色温、色调、RGB 曲线等创作控件生成 LUT，再编译成游戏原生资源。这些控件是编辑器的创作参数，不能声称原版已有这些独立字段，也不能从任意原版 LUT 唯一反推它们。

新增独立菜单项的静态证据充分：UI 项目列表、ConfigManager 档位范围、每档配置和 LUT 资源均已定位。尚未生成或部署新增滤镜包，不能把静态链路完整称作游戏运行成功。游戏内热更新、完整截图一致性、各画质下效果和新档位持久化仍待后续运行验收。

## 本轮目标身份

本机原版目录：`D:/ea-games/simcity_offline/SimCity：Cites of Tomorrow/`。

| 文件 | SHA-256 |
| --- | --- |
| `SimCityData/SimCity_App.package` | `a290bc0d81faf75c8a04e852ce39c859ad8651b64b10b03d6d8186393c2b4066` |
| `SimCityData/SimCity_Game.package` | `79a804494912d06b565b1ede1ce183586d5c2e3d1ac9668e3d176518341c59e2` |
| `SimCity/SimCity.exe` | `2b0aff527baa3aa536aca6c68332c208d1dbd904695f0f985d17d56b128d48ab` |

REA MCP 不在本轮工具列表，CLI 诊断也未成功，未修改工具配置。以下是直接解析 package、现存 Dev Beta 反编译资料，以及对上述 retail EXE 使用 PE/Capstone 只读反汇编的证据，不是 REA 会话产物。Dev Beta 的函数名称用于解释；retail 常量引用单独记录于 `tmp/filter-research-20261205/native-evidence.json`，不混用地址。

## 菜单到渲染的链路

1. 原版配置声明：`SimCity/Config/Properties.txt:56` 定义 `OptionPictureFilter 0x0EFE44D8 uint32`。`ConfigManager.txt:95` 默认 `$Off`。
2. `SimCity_App.package` 的 `67771F5C:40464200:696447EA`，`simcity.OptionItems.kGraphicsTab.kOptionPictureFilter` 定义 21 个 `optionStrings`，`firstIndex:0`，机制为 ConfigManager。`ApplyItemSetting` 发 `setOption(optionID,value)`；显示名称取 `Settings.json` 本地化表。
3. 配置总表 `00B1B104:40470000:00000000` 中三列并行：`05DAAFFF` option IDs、`05DAB000` 起始档位、`05DAB001` 结束档位（不包含）。`0EFE44D8` 的起止值是 `[0,21)`。
4. 每档资源为 `00B1B104:(40470100 | slot):0EFE44D8`，21 个已全部解码。各资源都是 42 字节、3 个字段。
5. 当前 retail EXE 在 `0x67E1E8` 读取 `0C106D02`，比较三部分资源 key，变化时调用纹理管理器重新选择纹理。另有初始化读取在 `0x688CC7`、`0x688CDA`。retail 中配置档位分组 `0x40470100` 的构造及总表字段引用也已找到。
6. 原版渲染脚本 `0469A3F7:40212005:00000000` 的名称/条件映射确认两个 Boolean 的语义。原版 HLSL 源片段 `0469A3F7:40212002:00000000` 包含场景和 WebView 的 CLUT 采样实现。

## 真正决定每档效果的字段

| 字段 | 类型 | 原版用途与观测 |
| --- | --- | --- |
| `0160B2B1` | Boolean | `configClut` 条件；slot 0 关闭，slot 1–20 开启 |
| `0C106D02` | Resource key | LUT 纹理引用；原版仅 instance 非零，type/group 均为 0；必须按纹理管理器语义解析，不能机械地精确查找 type=0 的条目 |
| `8368C7E8` | Boolean | `configColorBlindMode` 条件；只在 slot 18–20 开启。普通风格滤镜应保持关闭；不能把三个色盲档位完全当作普通调色预设 |

所有引用已定位到 `2F4E681B:00000000:<instance>` 的 RW4 纹理：32×1024，格式 21 / raw BGRA8，11 个 mip 层，每个 RW4 175,216 字节。其顶层是展开的三维颜色表，32×32×32 共 32,768 个 RGB 位置；实际输入映射和边缘保护以 shader 公式为准。

| slot | 原版繁中显示名称 | LUT instance |
| --- | --- | --- |
| 0 | 關 | `137A19DF` |
| 1 | 自然 | `1C3AF859` |
| 2 | 柔和 | `F5527A42` |
| 3 | 漂白 | `369478FB` |
| 4 | 復古 | `C9E0CE19` |
| 5 | 豔彩 | `08EC53D4` |
| 6 | 暖調 | `C8429CD6` |
| 7 | 褪彰色 | `BE12881A` |
| 8 | 冷調 | `E26D2EB0` |
| 9 | 懷舊 | `0BB74AC8` |
| 10 | 黑白電影 | `83EF9358` |
| 11 | 黑與紅 | `D04D68A3` |
| 12 | 橘與灰 | `12B733EE` |
| 13 | 甜美 | `37264CC2` |
| 14 | 藍綠與橘 | `B4FC0F57` |
| 15 | 褪色 | `3802AA53` |
| 16 | 綠色調 | `D7679F7B` |
| 17 | 白金 | `DF3F66BE` |
| 18–20 | 色盲優化 1–3 | `14561899`、`1456189A`、`1456189B` |

“褪彰色”为本机原版本地化文本，原样记录。截图 3–5 未标出选中名称，且机位不同，本轮不凭外观强行断言它们对应哪个 slot，也不从它们计算逐像素一致率。

特别注意：slot 0 的 LUT 并非 identity。关闭滤镜依靠 Boolean 禁用 pass；对保留的纹理做 729 个颜色探针，其输出与输入最大绝对差约 0.17157。制作中性基底必须重新生成并验证，不能把该纹理视为“无变化”。

## Shader 与可视化参数的关系

场景 2D strip 路径的关键代码：

```hlsl
float4 color = tex2D(screenSampler, uv);
color = saturate((color * 30 + 0.5) / 32);
float2 index0 = float2(color.r, 1 - saturate((floor(color.b * 32) + color.g) / 32));
float2 index1 = float2(color.r, 1 - saturate((ceil(color.b * 32) + color.g) / 32));
float3 clut0 = tex2Dlod(stripSampler, float4(index0, 0, 0)).rgb;
float3 clut1 = tex2Dlod(stripSampler, float4(index1, 0, 0)).rgb;
Current.color.rgb = lerp(clut0, clut1, frac(color.b * 32));
Current.color.a = sqrt(dot(Current.color.rgb, float3(0.299, 0.587, 0.114)));
```

不能改成普通二维 CSS filter 再宣称与原版一致。32 倍切片、30/32 输入缩放、半像素偏移、纵向排列、BGRA 通道和采样颜色空间都属于编译/预览契约。原版还保留 `tex3D(cubeSampler, color.rgb)` 及颜色矩阵相关片段，存在这些片段不证明当前每个画质配置都使用它们。

可视化创作应将“基底 LUT + 创作变换 + 混合强度”烘焙到新 LUT。可以提供曝光、对比度、饱和度、白平衡、色调、RGB/亮度曲线、高光阴影色轮，以及导入校准过的外部 LUT。编辑工程保存这些可再编辑的参数；最终游戏资源保存的是烘焙后的颜色表。对原版风格应支持选作基底，而不是尝试猜一组唯一滑块值。

单个全局 LUT 只能根据输入颜色改变输出颜色，无法独立表达景深、泛光半径、锐化、按屏幕位置变化的暗角或局部蒙版。上述空间效果需单独的后处理资源/着色路径，不属于本次 LUT 可行性结论。曝光滑块也只能在已有颜色动态范围内调色，无法从截图恢复已经截断的 HDR 高光。

## 新增滤镜的建议编译契约

一个新档位至少涉及：

- 独立 LUT instance 与 RW4，继承已确认的格式、方向及 mip 布局。
- 新配置档位。例如 slot 21 的组为 `40470115`，3 字段含新 LUT 引用；普通风格的 color-blind 条件保持 false。
- 配置总表 `0EFE44D8` 对应的结束值从 21 改为 22，其他 options 的三列及值全部保留。
- 设置菜单追加对应项目和双语名称；选中值经现有 `setOption` 路径提交。单独增加贴图不会自动生成菜单项，单独扩展菜单也不会加载缺失的配置档位。

新增 slot 和总表/菜单必须作为一个合并后的配置发布，防止多份滤镜 mod 抢占相同 slot，或整份 launcher JS 覆盖当前 OpenSCP 已有补丁。正式实现应由统一构建器分配并校验这些共享条目。现有档位替换在数据上更简单，但会改变原档位语义，不适合作为默认交付方式。

上述新增方案尚未进行打包和游戏验收；还需验证 ConfigManager 启动发现、已选档位恢复、名称与 locale 切换、多个自定义滤镜共存、普通滤镜与色盲模式切换，以及主要画质和日夜场景。是否能够不重启游戏换入同 key LUT 内容，当前没有证据；纹理 key 变化触发重选不等于磁盘内容热加载。

## 可操作的研究原型与验证

`tmp/filter-research-20261205/filter-lab.html` 是独立、可离线打开的研究原型，内嵌用户图 2 和全部 21 个原版 LUT。支持原版预设、前后对比线、曝光/对比度/饱和度/色温/色调/中间调/强度滑块、中英文切换、重置。

原型先按原版公式查 LUT，再叠加明确的研究用创作变换，采用 CPU Canvas 采样；正式烘焙器应使用同一变换顺序生成最终表。它不导出或部署游戏包，不作为产品功能完成的声明。输入是已截图的最终画面而非引擎该 pass 的原始输入，可能受抗锯齿、色彩空间、曝光和其他后处理顺序影响，所以预览不是游戏截图逐像素复刻。

已完成：

- 21 个菜单项、总表 `[0,21)`、21 个档位及全部纹理引用相互核对。
- 21 张纹理全部解析，顶层 BGRA → PNG → BGRA 回编码字节一致；未声称重建了完整 package 或验证了所有 mip 的重建。
- 原型切换预设、拖动参数改变画布、中英文切换与重置通过浏览器检查，无 page error。
- 原版滤镜与调参后界面均已截图，保存在同一 tmp 目录。
- 本轮未修改产品代码、数据库或游戏包，未启动 SimCity。

复现入口：`details.py`、`native-evidence.py`、`validate.py`、`make-preview.py`、`check-preview.py`，均在 `tmp/filter-research-20261205/`。核心验证产物为 `lut-summary.json`、`master.json`、`native-evidence.json`、`validation.json`、`preview-check.json`。完整解包资源留在忽略目录内，不提交原版游戏素材。
