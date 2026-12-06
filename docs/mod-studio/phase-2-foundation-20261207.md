# Mod Studio 第二阶段：上下文与首次使用流程

日期：2026-12-07。所属分支：`dev/rendering-optimisation`。基于 [第一阶段审计](phase-1-audit-20261207.md) 的前两个实施切片。

## 已实现

- 首次启动、设置页、配置缺失提示共用 `SimCityDataSetup`。自动发现可用资源位置，过滤缺少游戏资源标记/不可访问的候选并去重；多个副本由用户明确选择。扫描不会自动切换已有实例。
- 当前资源位置、候选选择和专家手输路径统一走现有 native settings 接口。原生验证成功才替换当前值，显示返回的规范路径；选错目录、取消选择或选择器失败不会丢失原配置。选择器打开和保存期间锁定操作，防止重复提交。
- 常规界面只说需要的 `SimCityData`，另行说明含存档内容的安装需要 `Games`。手输路径折叠。设置页不再重复展示两套资源目录配置。
- 新建项目明确选择创作任务，保留全部 9 种类型；没有默认地图。仅要求任务和名称，作者、分组、说明可后补。地图在创建前说明当前尺寸和扩展运行环境要求，code/gameplay 说明尚无完整专用可视化编辑器。
- 生产新建入口等待 store 创建/保存的实际 Promise。失败保留表单及输入并展示原始原因；成功才关闭；首次引导写入失败也不会再直接跳离页面。
- `projectCapabilities` 原样提取既有工作台分派、构建可见性和捕获规则；`isEngineManifest` 的原入口保留 re-export。覆盖旧字段别名、engine 开关、旧地图 workflow、原版变体源门槛、道路捕获别名。该适配层只读，不修改项目。

这不是新的游戏实例注册库：仍使用既有的当前 SimCityData 设置，候选列表用于选择本次使用的副本。没有迁移数据库、重建源快照、改变项目保存格式、改写原生构建配方、放宽安装冲突校验或增加官方 EXE 地图兼容承诺。

## 组件与数据边界

| 模块 | 职责 | 消费方 |
| --- | --- | --- |
| `src/components/game-setup/gameDirectory.ts` | 根据 native 证据派生就绪状态及候选；纯函数 | useGameDirectory 与测试 |
| `src/components/game-setup/useGameDirectory.ts` | 读取/扫描/选择；生命周期及异步提交保护 | SimCityDataSetup |
| `src/components/game-setup/SimCityDataSetup.vue` | 展示当前上下文与恢复动作；发出 ready/busy/saved 事件 | Onboarding、Settings、SetupGuardDialog |
| `src/lib/studio/projectCapabilities.ts` | 原工作台能力的只读适配 | CodeWorkbench、项目详情捕获页、旧 contracts 入口 |
| `src/pages/studio/components/project-creation/` | 任务目录、任务说明与表单提交类型 | ProjectFormSheet、Studio 项目页 |
| `src/locales/studio-setup.ts` | 上述流程的完整中英文文案 | 所有新组件 |

## 回归记录与范围

- Studio、Onboarding、新上下文/能力模块以及 useEditorPackages：**95 文件，361 项通过，2 项按既有夹具条件跳过**。跳过项位于 `blendSceneAcceptance.test.ts`，需要 `OPENSCP_TEST_SCENE` 与 `OPENSCP_TEST_RECTANGULAR_SCENE`；本次未配置这些外部场景文件，不作为本次已验证内容。
- 完整 `vue-tsc -b --noEmit`、改动文件 ESLint、前端生产构建通过。构建输出定向到项目 tmp，未替换本地 dist 或桌面打包产物。生产构建仍报告较大 chunk 的提示。
- 浏览器使用真实 Vue 组件，native API 返回由测试夹具模拟：中英文任务说明、作者留空、创建失败/重试、多实例选择、错误目录保留旧值、引导保存失败、键盘任务选择及可选设置展开均通过。
- 375px / 1100px、中英文、浅色/深色组合的 Onboarding、Settings、新建表单截图检查无根节点横向溢出；浏览器 16 组检查无 pageerror。浏览器证据和日志位于 `tmp/studio-phase2-20261207/`。它们验证界面交互，不替代真实 Tauri 文件选择器和 native 文件访问验证。
- 地图资源 EGB 测试原有 mock 缺失 settings 接口，会在无资源目录时产生额外错误提示；同一失败已在未修改的 `72705811` 隔离工作树复现。本次只补齐该测试的空设置夹具，未修改地图资源实现。
- 最终差异不含 `src-tauri/`、`crates/` 或 property-editor 冻结目录；建筑源材质、六槽/内景、生命周期和行为配方没有改动。未运行游戏或进行部署，未新增任何游戏运行验收结论。

## 下一切片

逐类将工作台的“源就绪、未保存、可构建、产物、试装目标”接到明确的任务状态和下一步动作；依照决策 CSV 收拢常规参数和高级覆盖。继续保持原构建入口、有效人工覆盖、现有项目数据和已验证渲染配方。内嵌教程在基础交互稳定后接入，不以教程替代这些流程改进。
