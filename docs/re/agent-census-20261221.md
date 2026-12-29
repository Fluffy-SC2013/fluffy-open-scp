# GlassBox Agent 全量静态普查

2026-12-21 · 零售版包数据与开发版反编译代码分列。未启动游戏、接触进程、修改 DLL、安装包或使用运行记录。这里的 Agent 指模拟运输定义及其在途事务，未把图形行人、模型变体、动态实例或每种载荷组合计成独立定义。

## 清点范围和证据

取本机 EcoGame 每个前缀版本号最高的 Scripts（26 包）和 SimCityData/SimCity*.package（11 包），不含旧补丁、用户模组及缓存。扫描 61,226 个索引行，26 份 5/2/14 AEB 共 36,268 条 UnitRule。按库和规则 ID 保留来源。检查了所选 Property 的声明列数，未见截断；所有运输、Sink、模板及非模拟记录父链均解析到末端。数据说明本机有这些定义，不证明每个 DLC 已启用或游戏加载优先级。

| 观察项 | 结果 |
|---|---|
| 模拟 TransportEntry | 437，基础 318，EP1 98，其他 21；另有 24 个 48E0C600 模板 |
| 模拟 SinkEntry | 1,489，基础 1,236；另有 10 个 48E0C500 模板，包含合法空父 54325F67 |
| 非模拟 | 459 条 C600、1,327 条 C500（含模板），按组配对命中 423 个运输与 1,299 个 Sink |
| 资源槽 | 434 个有槽、3 个空；声明的 ID 与容量等长。5 个初值列与槽数不同，保留原列，不补零推断 |
| 直接引用 | 264 个运输 ID 被规则直接引用，全部能查到；另 46 个车类定义挂在 6 个被引用别名下，余下 127 个未由这两条边解释，不能据此删除 |
| 运输操作 | 6,796 条有目标序列，5,048 条含发送标记，1,748 条为已有事务指定目标。另有无目标的绑定或载体操作，详见 actions |
| 上下文 | 1,266 条有目标但本条无运输 ID，其中 545 条也无显式 Handler。746 条显式 Handler 和运输默认值不同，含 745 条发送及 1 条重定向 |
| 接收 | 2,762 行 Unit/Bundle 声明，涉及 1,307 个 Sink；1,273 个被目标序列引用，交集 1,249 个。164 个 Sink 列出多个 Handler |

原始数据见 agents.json。下文 GB/、SC/、anonymous/ 相对开发版伪代码目录 D:/ea-games/simcity_dev/new-cource/SimCity2013-source-tree/src/。名称取自原始符号、已有资源词典及小写 FNV-1 候选名，未命名项保留 ID。不能将开发版的所有分支自动认定为零售版已启用。

## 1　定义、选择与装配

- GB/cEcoGameScripts/AddEntitiesFromGroupIDs.c:140–372 枚举 0A30A558 指定组的属性表，注册 ID 和 0E61772E 别名；AddBaseEntitiesFromGroupIDs.c:139,648 起按 0A30A557 枚举 Sink。主库 40800200:622B9CD7 指向 40E0C600/40E0C500，非模拟配置指向 40E1C600/40E1C500。注册依据是配置里的组，任意新组不会因此被发现。
- 父键 00B2CCCB 的组为零时按本组解释。例如 F00C6425 → 0EBF3FF5 → 48E0C600:305DC2AC。anonymous/FindNonSimProps.c 优先查询本地显式键 08E17ED7，然后按配对组查同实例，找不到时可回用模拟属性。非模拟文件缺失不能单独判为坏包。
- GB/cEcoTransportEntry/FillFromProps.c:31–100 将实例 ID、槽 07E0AD23、容量 07E0AD24、初值 08635E12、速度 0A2F86E4、变化量 0A2F86E5 等装入定义。速度还受全局参数影响。GB/cEcoGame/InitGame.c:424–443 建立默认 Handler 表 0A31A734。非模拟 0EB22775 选择路径过滤器，8 个运输显式选择，全部有对应路径记录。
- GB/cEcoGameScripts/IndexFromTransportEntryID.c 使用相同 ID 的候选区间与种子选索引；另一个重载按单 ID 查找。别名允许多个候选共享请求 ID，不能将它当成必选哪一台车的保证。
- 模拟上应区分 TransportEntry（蓝本）、EcoTransaction（创建者、来源、在途库存、规则与 Handler）、Handler 的运动状态、非模拟表现。GB/cEcoTransaction/Write.c:42–79 序列化身份和资源数量等。现有存档兼容性不能从静态字段推出。

## 2　生命周期

~~~mermaid
flowchart TD
  A[UnitRule 准备事务] --> B[装载资源并绑定]
  B --> C[Send 选择 Handler]
  C --> D[寻找本阶段可用 Sink]
  D --> E{可交付}
  E -->|是| F[自动入库或绑定接收规则]
  E -->|暂不可交付| G[等待或切换目标阶段]
  G --> D
  G --> H[Revert 回到创建者处理]
  G --> I[Destroy 释放]
  F --> J[Redirect 更新来源和路由]
  J --> D
  F --> I
~~~

1. GB/cEcoUnit/RunRule.c:139–164,437–451 与 GB/cEcoGame/CreateTransaction.c:61–160。带运输 ID 的准备规则可以先建立并绑定事务，后继填写资源再发送。创建记录 Creator 与 Source 的槽和戳，复制运输槽；空槽有从操作推导资源的分支。绑定已存在时再创建有销毁旧事务的风险。旧分析器的 creates_transport 位更准确地说是发送标记，不保证本条负责分配事务。
2. SendTransaction.c:28–43 优先用规则显式 Handler，缺省按实际运输 ID 查询。RunTransactionOps.c:32–57 先校验槽戳，再派发 Add、Destroy、Revert、Redirect。DoAddTransaction.c:27–50 要求已注册的 Handler 索引，才会调用 AddTransaction。单写一个新 Handler 名不会产生实现。
3. GetInitialDestinations__2.c:40–100 与 GetNextDestinations.c:44–134（均在 GB/）按每项三个字段读取目标、时间下界和上界。旧解码器把第三字段叫 speed，本普查按伪代码改在 stages 中输出 bounds。首阶段立即开始；后续下界非负开启下一阶段，负值表示同阶段备选。切换时增量加入寿命，具体消费方式由 Handler 决定。本样本上下界相等，不作现实秒数换算。
4. 有 5,165 条单阶段，1,600 条两阶段，22 条三阶段，9 条四阶段。1,239 个销毁标记 0、260 个撤回标记 1。开发版 2 可回到首阶段，样本未发现。例：116BBC8A 的五个目标同阶段；A3832149 依次为 698E3198、+30 转 59ADE1B5、+30 转 44A0D454、+90 销毁。阶段时限不能自动解释成逐件邮件年龄。
5. DoRedirectTransaction.c:62–142 可更换规则、运输、Handler，更新 Source 和出发位置；Creator 可继续作为撤回依据。若新类型有槽，GB/TransferBins.c 只复制同 ID 的正数量，且截断到新容量。换车与转乘不能假定货物无损。
6. DoRevertTransaction.c:46–136 查创建者引用。有事件槽 9 时可绑定并运行 TransactionReverted；其他分支将同名库存退回并按容量截断。DoDestroyTransaction.c:34–74 移除并释放槽。销毁没有同等退款语义，撤回也不保证创建者仍存在或有足够容量。

## 3　Sink 如何发布、被选中与交接

**发布**　GB/cEcoGame/InitSinkEntryHandlers.c:50–80 按 0C7CB094 解析已注册 Handler。AddUnitSinks.c:67–137 创建实例和容量。定义中 0A810F28 是关键资源，Unit/Bundle 用 0A2725CE、0A2725CF、可选 0AF38802 绑定接收规则与关键资源。相同 Sink ID 可以有多个业务接收者。

**容量**　GB/SinkCapacity.c:65 起检查模拟状态、Unit 与全局标志、本地和相连单元资源测试。通常发布剩余空间，0B555629 反向时使用现有数量。0DA7921B 可查相连单元，0E7A94FF 调节数量，缺少关键槽的特定分支返回 10。885 个 Sink 显式反向，194 个显式连接。生产者可用现有库存吸引取货车，消费者可用空位吸引送货车。

**寻路**　SC/cTransportTraffic/FindNextDestination.c:23–42 依序寻找有总容量的候选池。UpdatePathPools.c:39 调用 PropagateDistances，GetDirectionFromPool.c:30 将路段 Sink 容量交给 GB/cPathRouteInfo/FindBestDirForSegment.c:84–138；同段可用目标、两端距离、方向边成本与平局扰动都会影响结果。FindBestNextSegmentAndDir.c:58–90 还检查路径位图、掉头代价。路径表 0D6498E8 构造 256 位过滤器。SC/cTransportVehicle/CheckSink.c:50–72 再检查可用和已分配容量。由此不能把算法简化成选择直线最近建筑，亦不能假定出发时锁定唯一收件人。

**交接**　GB/cEcoGame/CanDeliverTransaction.c:46–129 检查接收方仍在模拟，必要时绑定事务并调用 CanRunRule。DeliverTransaction.c:142–200 有两条路径。显式路径让接收规则操作在途槽，若执行后仍绑定就销毁；成功改派会清掉绑定。AutoDeliver 会检查同名槽与容量并自动合并，再执行适用规则。最后刷新仍有效的 Sink 容量。本轮 437 个有效模拟属性表都未显式设置 0ADDB13F，开发版还会读取全局默认值，不能据缺省值断言所有实例的模式。

## 4　Handler 能力与边界

表内三个数字依次为默认使用该 Handler 的运输定义、列出它的 Sink、显式使用它的有目标规则。多 Handler 的 Sink 重复计入，规则未显式指定时不计入末列。

| Handler | ID | 定义 / Sink / 规则 | 行为依据与限制 |
|---|---|---:|---|
| CarTraffic | 54ABDF8C |243 / 485 / 1095|车辆路段、交叉口、目的地与车道，见 cTransportVehicle/CheckSink、UpdateVehicleDestination |
| PedestrianTraffic | E7565405 |52 / 143 / 2484|行人路径池、建筑内外切换和过街，见 cTransportPedestrian/TakePathToSink、AgentAtSink |
| Helicopter | 8136C3AA |38 / 115 / 152|动态更新目的地、高度与接近交付，见 cTransportHelicopter/UpdateSinkAndState、CheckForDelivery |
| Pipe | 6DE71541 |33 / 257 / 69|按道路几何、最大附着距离、容量和路径池传递。cTransportPipe/cPool/FindSinkAttachment:41、SimulateAgents:209,278–287,414。不只运水电，也传报警和技能 |
| Radial | 1A65986C |25 / 68 / 208|cTransportRadial/Update:257–329 以速度乘年龄构造可达半径，再查容量和交付条件 |
| Signal | 34F64DCD |18 / 303 / 744|开发版 cTransportSignal/AddTransaction:34–65、Update:50–110 按 Source 查该单位 Sink 并等待时限；不宜当任意跨城广播 |
| Airplane | C086C6EB |10 / 8 / 8|cTransportAirplane/FindNearestValidSink、CreatePathForAgent 及进近路径 |
| DroneTraffic | CAD37BD0 |6 / 30 / 22|零售 EP1 数据与名称哈希命中，含医疗、警务、消防载荷；开发版 12 项表无对应实现，未确认导航算法 |
| HeavyRail | 4B277752 |5 / 68 / 112|cTransportRail/Update:307–424 的线路、区段与任务 |
| Boat | 6AFE622F |4 / 95 / 130|复用 cTransportVehicle 类，独立类型与目标，不能仅换船模就获得通航能力 |
| LightRail | A63DDC77 |2 / 80 / 201|与重轨共享类，独立类型与入口 |
| Direct | BCC56192 |1 / 2 / 0|cTransportDirect/Update:125–204 比较候选距离与可交付性，不能从定义数推断启用 |
| Venue | E6BBD7DE |0 / 0 / 0|开发版 cTransportVenue/SimulateAgents 的排队和聚集分支，零售样本未命中 |
| 未定名 | 7DD0624F |0 / 2 / 0|仅 7F7447BA、AC4D3934 与 Pipe 并列，未证实注册 |

开发版 12 项注册见 [注册表](traffic-handler-types-and-police-correlation-20261030.md)。零售数据里的 12 种默认值与它相差 DroneTraffic 和 Venue。不能用开发版注册表当零售白名单。

## 5　无 DLL 修改的边界

| 目标 | 当前静态结论 |
|---|---|
| 自定义载体身份、容量、载荷、别名、速度、路径过滤和外观绑定 | 有明确数据入口与原生装配代码。需沿已声明组、资源定义与非模拟绑定生成 |
| 新业务、收件资格、跨阶段改派、拒收补偿、超时撤回 | 可组合原生规则与既有 Handler。新规则库加载、全局注册、RCI 挂载和游戏验收仍独立待证 |
| 精确指定每封信的收件人、跨改派一直保留绝对年龄、任意 Agent 脚本 | 所查结构未证明通用支持。Creator/Source 是引擎引用，Handler 的 Age 也不等于规则可读的业务年龄 |
| 新寻路算法、全新 Handler、任意 Lua 运行时回调 | 没有发现靠上述数据字段注册新执行代码的入口。Lua 可在构建期生成同一套数据 |

实际样例：E99F8B9D（Power）在 2A68B06F 走 Pipe 到 6DAA42EB，+45 撤回；8167F62D 仍指同一目标却覆盖成 Signal，+0 销毁。BDCB224F（FireAlarm）在 957092E2 走 Pipe 到 6D1A2BC0，+12 撤回；250DB915 走 Radial 到 8AC42C3B，+8 撤回。水 02957CE3 携带 Water 和 Germs，污水 C242F704 携带 Sewage。工厂车 28A75FF6 同时声明 Freight、ProfitToken、车辆与密度槽。蓝图应分开提供载体、发送通道、分阶段目标、接收协议和失败策略。

**未闭合项**　规则 536655D7 引用未找到的 CA3E5AFF；11 个不同接收规则 ID 在读取的 UnitRule 中未匹配，详见 unmatchedReceivers。341 条有目标记录存在至少一个未找到的目标或候选 Handler 与声明不一致，其中 256 条涉及 9584AE26。不能把单个备选不匹配判为整条线路无效。缺少上下文也不能擅自选车。未做新增资源加载或实机验证。

## 复跑

~~~powershell
$env:TEMP=$env:TMP=(New-Item -ItemType Directory -Force tmp/agents-20261221).FullName
python -B probes/runtime/agent_census.py --game-root 'D:/ea-games/simcity_offline/SimCity：Cites of Tomorrow' --out tmp/agents-20261221
python -B probes/runtime/verify_agent_census.py tmp/agents-20261221/agents.json
~~~

carriers.csv 供按名称、槽和过滤器筛选，sinks.csv 列声明，routes.csv 每行保留来源库和阶段。agents.json 含父链、包索引统计、解码哈希、接收行、引用、规则的载体操作和路径过滤映射。候选 Handler 只用本条显式字段或本条运输默认值。测试固化本机版本计数、空模板、零组继承、别名、分阶段、同载体跨通道，并注入错通道、父链环及合成重复标记。
