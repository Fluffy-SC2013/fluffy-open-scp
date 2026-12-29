# OpenSCP 原生版逐页核对记录

此前在 Windows 上打开了侧栏 14 个页面，对照旧版源码、原图和原生窗口检查。右栏记录仍需补齐或复验的内容。进入页面、通过流程测试和整页一致是三种不同的验收结果。目前没有把任何一页标为完全一致。

## 所有页面共用的组件

对照 `src/components/layout/` 下的 Navbar、WindowControls、SidebarNav、TabBar 和 `src/styles/tokens.css`。原生实现集中在 `src/ui/navigation.rs`、`window_controls.rs`、`shell.rs` 和 `notices.rs`。下文原生路径从 `crates/openscp-desktop/src/ui/` 起算。

- 标题栏、侧栏、标签栏与控件沿用原版样式。核对了深浅色 14 项基础色值、两套侧栏选中色和浅色悬停色。把窗口按钮移出拖动区，并给右侧三个按钮保留固定宽度。小屏幕按显示区域调整启动尺寸。
- Windows 150% 缩放实测最大化、还原、进入和退出全屏、最小化、恢复与关闭。缩至 960 × 600 逻辑像素、后台读取期间点击右上角关闭，进程正常退出。
- 隔离测试窗口按 150% 缩放换算鼠标坐标，向 14 个侧栏入口逐一发送按下和松开消息，断言目标页面。实测侧栏收放、标签切换、通知、Ctrl+K 键盘选页、中英切换与设置入口。模拟 500 ms 写操作时仍能连续切换文档、笔记、源文件解析和概览。页面读取等写操作完成后刷新。
- 尚未逐项覆盖多显示器跨 DPI 拖动、每个弹层的键盘焦点顺序和所有缩放比例下的截屏对比。

## 按侧栏顺序检查

| 页面 | 旧版参照（src/pages 下） | 原生组件与已核对内容 | 差异或尚未覆盖 |
| --- | --- | --- | --- |
| 概览 | overview/index.vue、overview/components、usePackageStats、useRenderTelemetry | dashboard、dashboard_summary、dashboard_charts、dashboard_hover、dashboard_timings、dashboard_recent。原生组件的离线核对见下文 | 待实机对照。日志入口可查已保存事件与离线日志，未提供进程捕获 |
| 文档工作区 | workspace/index.vue | documents、document_tree、markdown、preview。文档树、弹窗、标签、选区和预览的离线核对见下文 | 实机视觉和输入法待核对 |
| 笔记工作区 | workspace/notes.vue | notes、packages/notes。资源与效果分类、筛选、TGI 批注与跨页访问 | 长文本、批量记录与失效引用的全部空态未逐项确认 |
| 源文件解析 | packages/index.vue | packages 下的 explorer、workspace、rows、inspect、notes 和 mesh。目录、多包标签、可调三栏、虚拟列表、五列资源、筛选、右键、批注、十六进制及属性查看、网格导出 | 仍需按资源类型逐项核对预览、专用属性编辑器与全部快捷键 |
| 开发工作台 | studio/index.vue、studio/components | projects、project_forms、project_dashboard、behavior。项目和分组、日历、项目总览、行为表单、已有图编辑、保存回读和 Actions 入口 | 尚缺旧图自由拖线、空工程创建全套建筑场景和日历方向键。未覆盖所有项目模板 |
| 地图面板 | studio/panels/map.vue | studio_tools/region、scope。真实区域、资源层、地块和道路。独立 GPU 编辑器支持地形编辑 | 面板是俯视图，旧版内嵌 3D 仍缺。末轮调试版真实区域生成概览耗时 3.74 秒 |
| Raster 绘制 | studio/panels/raster.vue | studio_tools/raster。用途、目录筛选、输入和 PNG、JSON 导出 | 高级招牌、涂鸦配方及字典写回仍缺 |
| devtool | runtime-observer | analysis。已存事件、离线日志和筛选，列表复用读取结果 | 未在游戏进程内做实时采集，未验证实时监控 |
| 设置 | settings | settings_page、shell。路径、语言、主题、共享开关和设置持久化 | 未更改数据库位置与迁移流程。已有用户的全部设置组合仍需复验 |
| 常见文件类型 | knowledge/index.vue | library。类型表、类型 ID 与说明，类型 ID 使用等宽字体 | 仍需核对所有窄屏滚动、跨页跳转 |
| 渲染管线简介 | knowledge/index.vue | library、markdown。原文加载、主题切换和正文排版 | 仍需逐图核对长文、代码块与锚点 |
| GlassBox 引擎简介 | knowledge/index.vue | library、markdown。原文加载、主题切换和正文排版 | 仍需逐图核对长文、代码块与锚点 |
| 反馈与建议 | feedback | support。表单、多行输入、本地校验、Markdown 和 GitHub 入口 | 未登录或实际提交反馈 |

侧栏之外的项目文件、工作流、相机、分发、活动记录、构建和 GPU 编辑器在各自流程中单独检查。尚无全部子页逐项等价的证据。旧版源码留作对照，原生发行包的依赖树和文件清单由 `scripts/package_native_desktop.py` 检查。

## 概览的单页回归

仅用 GPUI TestPlatform 在内存中布局与派发事件。测试使用模拟字体尺寸，不启动 Windows 客户端。按项目约定把 TMP 和 TEMP 设到项目临时目录后运行。

~~~powershell
cargo test --locked -p openscp-desktop --features shell-smoke,overview-tests -- ui::shell::dashboard --test-threads=1
~~~

- 页头随页面滚动。分别点击文档、package、日志和查看全部，验证目标路由。四项指标按原版展示，资产沿用 data-source.ts 的预留值 0。
- 验证载入、空数据、失败和刷新保留快照。按 600、620、720、850、1100 像素的断点检查不同组件。打开侧栏时另测 960、1101、1280、1920 像素的中文深色与英文浅色界面。
- 在多包样本上核对数量图、两张趋势图的悬停位置、语言切换与各卡片边界。汇总卡片与渲染耗时之间只保留 12 像素间隔。690 像素单列布局必须容纳 228 像素的八行图表。
- 在独立数据库中打开合成 DBPF 的历史记录，核对索引、未变化时不重扫、近七天渲染耗时的排序、取消清空及确认清空后的数据库回读。
- 尚待实机核对字体、图标、指针命中、滚动流畅度与过渡动画。数值采用位移和透明度动画，未复现 CSS 三维翻转。日志文案按当前原生监控台实际能力显示。未验收后续菜单。

## 文档工作区的单页回归

以 `workspace/index.vue`、`WorkspaceTree.vue`、`DocumentTabs.vue`、`DocumentStatusBar.vue`、`MarkdownEditor.vue`、`markdown-input.ts`、`FMarkdown.vue` 和 `FCode.vue` 为对照。按项目约定设好 TMP 和 TEMP 后运行。

~~~powershell
cargo test --locked -p openscp-desktop --features shell-smoke,overview-tests -- ui::shell::library::documents:: ui::shell::library::markdown:: ui::shell::library::preview:: --test-threads=1
cargo test --locked -p openscp-app --test native workspace_versions_notes_events_and_configuration_survive_restart -- --exact --test-threads=1
~~~

- 测试平台启动完整的 GPUI 根组件和文档页，使用独立数据库、文档目录与模拟剪贴板。通过鼠标和键盘分别从空白处、目录、文件打开菜单，检查 28 像素行高、400 像素弹窗、移动目标选择以及取消。
- 新建子目录和文档，插入加粗占位文本，切换标签后直接输入中文和表情符号。更名和移动父目录后再保存，重读会话检查新路径和内容。另测同名冲突、文件丢失、外部修改后的保存冲突、旧目录同步和中键关闭。
- 编辑器分别核对标题、引用、列表、缩进、围栏、链接、表格和行内格式的文本与选区。预览核对宽度、折叠与展开后的高度、复制内容，以及 JS 和 TS 在明暗主题的关键字、数字、字符串颜色。
- 原版预览使用 Shiki。GPUI 使用 Tree-sitter，以上测试不覆盖所有语言和语法组合。嵌套在列表或引用里的围栏交给原生 Markdown 组件渲染。真实字体、系统输入法、缩放和动效仍需 Windows 实机对照。

## 渲染与交互

- 场景同时检查建筑、地面、道具、树木、白模、昼夜、停电和撤销。测试场景用 94C243EB 原始模型，2,848 个三角形，148 个场景单元，17 处道具共用 5 个网格。移动一个道具后撤销可恢复原帧。
- 交互帧用 4× MSAA，静止后增加偏移采样，贴图使用线性空间过滤。独立建筑 4DE9912B 以 2048 分辨率同场景渲染为参照，以同样的 4× MSAA 对比逐像素和逐采样点计算立面材质的 RGB 绝对误差。正交视角下降 60.0%，透视视角下降 56.7%。这不衡量与旧版渲染器之间的差距。
- 1080p、204,800 三角形的 60 帧连续镜头与白模切换，网格与纹理重复上传量为 0。GPU 帧耗时不含工程打开、解析和首次生成地图。尚未达到所有项目秒开的验收标准。
- 此次核对限于原生编辑器、文件与离屏 DX12 输出。未启动 SimCity，未更换安装目录的包或运行库，未进行游戏内验证。

## 回归记录

- 核对范围为 dev/rust-refactor 的 10d572cf、74c2a202、0e5ae0b9、d5a9d070、a5785b4e。Windows 真实窗口检查使用 `shell-smoke` 与 `--isolated-smoke`，写入仅限测试工程。窗口操作脚本见 `window_smoke.rs`，跨页检查见 `smoke.rs` 和 `workspace_smoke.rs`。
- openscp-app、openscp-project、openscp-desktop 合计 129 项通过，包含依赖本机地图、资源包和 DX12 的测试。数据目录预检 8 项通过。隔离跨页流程到达第 216 步并正常退出。
- 资源浏览用 7,657 个条目、42 个树节点的真实包检查多包切换、搜索、树和可见行十六进制格式化，另验证了网格导出。地图检查覆盖 11 个区域、7 个资源层、8 个地块和 225 条道路。
- 现有图与配方、保存回读、第三方字段保留、编译失败路径、撤销和外部文件冲突分开检查。未用真实存档验证编辑结果，也没有把离线测试计作游戏内验收。

## 交付包及计时范围

- Windows x64 Release，EXE 的 SHA-256 为 `7cee860f61d7fd2b0900481ec8785c1decd10e6af550805557f94e67778413db`。解压后核对了 EXE 和 142 个资源文件，保留同级 resources 目录。
- 窗口操作用带有测试入口的构建，发行包未编入自动点击。最后一次隔离窗口测试在模拟写入期间切换文档、笔记、源文件解析、概览分别用了 24、24、32、33 ms。这项计时从发送鼠标事件到活动页面改变，未计入全部数据就绪。之前的优化构建出现过 168 ms 的单次峰值，无法据此认定菜单在所有负载下流畅。
- 本机 RTX 5060 Laptop，1080p 离屏测试记录的 GPU 完成时间如下。数值取本轮回归的第 95 百分位，涉及的文件打开和首帧另计。

| 负载 | 样本帧数 | P95 |
| --- | ---: | ---: |
| 20.48 万三角形，移动镜头同时切换精细与白模 | 60 | 1.01 ms |
| 4096 地形旋转镜头 | 30 | 2.25 ms |
| 4096 地形笔刷 | 30 | 3.86 ms |
| 2048 Lot 笔刷 | 30 | 12.13 ms |

从交付目录直接运行 EXE，启动参数分别传入旧金山地图测试的 package.json 和隔离场景 asset.lot.json。记录从请求开始到 DX12 首次呈现，未启动游戏。隔离启动不访问生产设置，本表的 Lot 打开计时不包含通过用户游戏目录解析全部关联建筑的流程。

| 工程 | 第一次创建窗口 | 第一次呈现 | 第二次创建窗口 | 第二次呈现 |
| --- | ---: | ---: | ---: | ---: |
| 地图 | 0.77 s | 7.14 s | 0.83 s | 4.86 s |
| Lot | 0.77 s | 7.41 s | 0.71 s | 5.46 s |

作为参照，同轮启动调整前的原生构建 0e5ae0b9，地图和 Lot 首次呈现分别为 6.50 s 和 4.45 s。应用首次打开仍有明显等待，本轮不能确认 Lot 冷启动变快。分段计时在一次调试运行中记录到地图文件读取 0.54 s、DX12 设备就绪 3.85 s、渲染管线就绪 4.91 s，后两者为从启动开始的累计时间。

单独使用真实游戏资源和干净的测试地块进行 2048 × 2048 离屏渲染。管线预热后，从打开到首帧读回用时 0.50 s。调整编译调度前后的日间、白模、移动镜头、移动镜头白模、夜间和停电 6 张 PNG 分别逐文件核对 SHA-256，结果相同。该检查只覆盖本轮两个原生构建，不表示与旧版 WebView 画面完全一致。
