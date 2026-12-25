# UnitRule 第三课：抢劫如何从塔楼库存变成行动，再回塔回收

2026-11-28。本课以实机目标Unit393、去程事务`(184,156)`、回程事务`(2015,16)`为案例。依据分为原始AEC源文、晚版AEB字段、Property接线、开发版原生反编译与连续运行记录。重建的解释不冒充主游戏原始ER2源码。

配套机器可读样本：`docs/re/fixtures/unit-rule-robber-case-20261128.json`。生成器为`probes/runtime/hero_villain_semantic_case.py`；包含29条规则、原文与宏调用位置、原始数量编码、类型明确的引用、两种接收映射、运输父链及33条案例执行记录。它是解析器/链接器的研究样本，不能生成等价游戏包。

## 1. 先看存储在哪里

| 状态位置 | 本案例含义 | 典型字段 |
| --- | --- | --- |
| 塔楼local bin | 可用手下、犯罪类型库存、回程接收额度 | DrVuHenchman、CriminalRobber、CriminalHome |
| 去程事务agent bin | 在途身份、财富分档、警力需求、车辆标记 | Criminal、CriminalRobber、CriminalWealthLevel、CarW2 |
| 犯罪目标local bin | 当前在楼内处理的犯罪及结果 | Criminal、CriminalRobber、CriminalLevel、CriminalXP |
| 回程事务agent bin | 已从目标本地重新装载的身份与结果 | Criminal、CriminalRobber、CriminalXP |
| 城市global bin | 城市级计数、奖励暂存及点数 | Villain_HenchmenSent、Temp、VillainPoints |

`agent`在这套规则里表示当前关联事务的资源空间，不表示一个独立执行这段脚本的“人物对象”。同一资源名在local和agent中是两份状态；读写哪份由作用域决定。

犯罪行为没有从头到尾保持一段事务：去程交货后解除绑定；目标本地处理；之后创建新的回程。业务关联必须跨越存储与生命周期，不能只沿transaction slot追踪。

## 2. 按钮如何开始一条规则链

塔楼bundle `41EFC700:573AD901`在player列`0ED068B2`挂`2CDC7BFA`=`VillainBase_SendHenchmen`。规则名不会自行成为按钮；player列注册、Unit/bundle挂载及UI接线是独立依赖。

原始规则的核心指令：

```text
applyCount 1
flags -if OpenForBusiness
global DrVu_Imprisoned is 0
local DrVuHenchman atLeast 1
local CriminalsAtLarge out Criminal@local
local CriminalHome out Criminal@local
onSuccess VillainBase_CheckCriminalsForSend
```

此处`Criminal@local`是动态数量表达式：读当前塔楼的Criminal数量，用作另一个资源操作的数量。它既不是字符串，也不是对Criminal资源本身执行out。

`CriminalHome`在这条接线中是回程sink使用的数量状态。派遣时增加、接收时减少；不能把它直接当作“塔楼空闲手下数”或“住宅建筑数量”。它不必与本地Criminal库存相等。

规则执行有各自的条件与副作用。整条链不是一个失败后回滚全部前序变化的事务：后面的奖励失败，并不会自动撤销派遣或回收。

## 3. 宏展开如何得到一名抢劫犯的派遣规则

原文宏调用为：

```text
create VillainBase_SendCriminalType(CriminalRobber CriminalMugger 2)
```

这里三个参数依次是犯罪类型、下一类型、财富分档。对应展开规则为`EF55FE9B`=`VillainBase_SendCriminalType_CriminalRobber`，不是另一个手写函数。

该展开实例的核心指令如下，来源仍保留宏定义行与调用行：

```text
maxApplyCount
local CriminalRobber in 1
local CriminalsAtLarge in 1
local Criminal in 1
local DrVuHenchman in 1
global Villain_HenchmenSent out 1
options -createAgent CriminalRobber_Car -perApplication
agent CriminalRobber out 1
agent Criminal out 1
agent CriminalWealthLevel out 2
agent CarW2 out 1
agent PoliceNeeded out 1
options -sendTo Nowhere -switchTo CriminalRobberTarget 11
options -or W2CriminalReturn -or CriminalReturnAbandoned -or W2CriminalReturnBackup -or MovingOutOfTheCity_Crime
chain VillainBase_SendCriminalType_CriminalMugger
```

每次应用消耗塔楼四项local量，填充事务载荷。`-perApplication`要求保留每次应用创建agent的语义，不能把批量执行随意改写成一个装N单位载荷的agent。应用次数仍受库存、容量和原生规则计算约束。

`maxApplyCount`不是普通整数0；AEB中的原始min/max值必须保留并按原生契约解释。没有资源操作的转发规则也可能继续跳转，不能以探针applyCount=0就认定链没有执行。

`-switchTo ... 11`定义运输目的地阶段，不是“规则睡眠11秒”；后续`-or`属于该阶段候选列表。精确时钟基准由运输handler决定，不能换算成墙钟时间。

`chain`同时配置success和fail后继；没有某类库存时也可继续检查下一犯罪类型。若教程或编译器把它写成只有成功才进入下一条，会改变原版行为。

## 4. 到目标后，去程的载荷如何落地

以下主游戏规则没有恢复原始名字，保留ID。作用域由AEB flags与资源段核对，不把二级资源段一律叫nearby。

| 规则ID | 本案例直接作用 | 解释边界 |
| --- | --- | --- |
| `9E8CD940` | agent Criminal和CriminalRobber各消耗1；local CriminalRobber加1、CriminalLevel写入2 | 是现场接收，不是这一步已完成抢劫 |
| `C8D5531F` | 用fromBin动态数量把财富、警力需求、经验等事务量转入local | AEB的999999占位需要动态替换，不能按字面转移999999 |
| `7DC20A2A` | 本案例local Criminal0→1，结束去程绑定，并继续本地处理链 | 不能把解绑等同于整个犯罪结束 |

前两个步骤发生在tick6038。同一个目标接收前local犯罪状态为0，接收后使用本地资源表示进行中的犯罪。

此后目标运行自己的规则。tick6099的完整记录包含`74715929`、`A954C57E`等处理及后继调用，随后进入回程创建链。样本保留它们的原始资源操作和成功/失败边；未命名的资源及事件保留ID，没有仅凭一次净变化编造完整抢劫业务公式。

## 5. 回程是目标创建的新事务

| 顺序 / 规则ID | 静态与运行证据 |
| --- | --- |
| `024E2E79` | AEB携带transport ID `F00C6425`；运行时从无绑定变成新回程`(2015,16)` |
| `ACBD628E` | local Criminal与CriminalRobber各消耗1，回程agent对应量各增加1；本地CriminalXP增加1；另保留一个未命名资源的动态转移 |
| `74222EE8` | 清理本地CriminalLevel，双边链到经验转移 |
| `26480816` | local CriminalXP消耗1，agent CriminalXP增加1；双边链到财富分档检查 |
| `A85404ED` | 本实例local CriminalWealthLevel消耗2，agent对应量增加2，进入W2回程发送 |
| `F69F363A` | 测试agent CarW2=1，发出回程并解除目标绑定 |

财富分档还有其它检查分支，不能只复制W2一条当作所有犯罪车辆的完整发送链。

`F00C6425 → 40E0C600:0EBF3FF5 → 48E0C600:305DC2AC`运输父链完整闭合，handler=`54ABDF8C`，即CarTraffic。父链提供Criminal、犯罪类型、财富、经验、CarW1/W2/W3等载荷bin与容量。没有transport的bin声明，仅写`agent Resource out1`不构成完整的新资源支持。

新事务的creator/source属于犯罪目标，不再是原来的塔楼。这是实际创建边和事务头证据；不能依靠creator一直等于塔楼来保持业务归属。

## 6. 回程为什么可以进入 V 博士塔楼

回程规则`F69F363A`的四个transport候选，按原始顺序为：

```text
W2CriminalReturn             4D2B2583
CriminalReturnAbandoned      E325F65C
W2CriminalReturnBackup       4E9A9329
MovingOutOfTheCity_Crime      AB3A9BB9
```

它发送的是sink种类，不是塔楼UnitRef。四个候选的life均为(-1,-1)，没有在此设置四段不同计时等待。

塔楼bundle的并行数组提供实际入口：

```text
0A2725CE[index=2] = W2CriminalReturn / 4D2B2583
0A2725CF[index=2] = VillainBase_AbsorbCriminal / 812FDEAC
```

两个数组必须按索引配对。独立排序、截断或者把相同接收规则去重，会破坏入口关系。

sink `40E0C500:4D2B2583`的关键字段与原生解释：

| 字段 | 声明 | 含义 |
| --- | --- | --- |
| `0A810F28` | CriminalHome | 用它提供接收数量 |
| `0B555629` | true | key resource invert：在其它gate通过且无modifier时，容量取amount，不是capacity−amount |
| `0D6727D0` | Criminal | 对接收楼的库存做额外资源测试 |
| `0D6727D1` | true | 资源测试invert：本地Criminal amount等于其capacity时排除该sink，不是对agent身份做布尔取反 |
| `0A810F29/2A` | bits8、20、15、11均false | 建筑控制位gate；未恢复正式枚举名的位不猜名称 |
| `0C7CB094` | CarTraffic | 接收运输handler条件 |

原生`cEcoUnitEntry`把额外资源测试解析成具体bin索引和值；`SinkCapacity`先检查模拟状态、控制位和资源测试，再返回容量。对本案例可以理解为：塔楼持有正数CriminalHome，并且Criminal库存没有达到上限等条件通过时，向CarTraffic发布可接收容量。

容量并不独自决定最终去哪栋楼。`SetInitialDestination`、`UpdateDestination`检查候选sink的path pool、可达距离场以及sticky destination配置；到达时还要满足接收规则。不能仅凭总容量大于0就保证某一辆车能到达，也不能把这里概括为已证明“严格选择最近建筑”。

**一个重要限制：这个sink并非塔楼专属。** 原版bundle `40E0C700:290A7678`同样挂`4D2B2583`，但接收规则是`4E60BF5E`；该bundle被模板`48E0C000:2C4E2E0F`引用。共享sink可以有不同接收处理。

因此能够确认的是：这条回程确实进入塔楼，且塔楼有完整的公开接收接线；不能由此推出“所有兼容楼/所有布局下都强制回原塔楼”。已检查的目的地选择函数没有把旧creator当作指定塔楼地址；本轮未记录完整候选池及选择排名，不能补造某个候选为何胜出的唯一原因。用户在当前城市观察到回塔，与以上机制不矛盾。

## 7. 塔楼接收：身份回收与经验兑换分别处理

原始AEC接收链提供最适合教学的失败分支：

1. `AbsorbCriminal`转入`RemoveCriminalHome`。
2. `local CriminalHome in1`消耗一次接收数量，`chain`保证继续检查agent。
3. `CheckAgent`测试agent Criminal，清global派遣计数及临时量，进入经验处理；缺少Criminal则走另一条扣减手下分支。
4. `AbsorbCriminalXP`消费agent CriminalXP，以每点50填充global Temp。没有XP时onFail仍进入按类型回收。
5. `XP_Apply`用Temp兑换VillainPoints；不满足条件时，后续仍有清Temp并继续回收的路径。
6. `...CriminalRobber`消费agent的CriminalRobber和Criminal，增加塔楼对应类型、Criminal和DrVuHenchman，再检查解锁。

实机回程`(2015,16)`于tick6114进入上述链，最后恢复三项库存。由于当时VillainPoints满6000/6000，经验被消费、Temp增加50，兑换检查失败，Temp随后清零，但手下仍回收。

这证明成功/失败是各个规则的分支结果；“返回成功”“赚到经验”“点数实际增加”“回收库存”不能折叠成一个布尔值。也不能直接用nativeRunReturn或applyCount替代整条业务的成功判定。

agent身份载荷消费后，seq4106原生destroy把事务slot2015的stamp变成17并置inactive。探针需要在身份载荷归零后仍跟踪该事务，才能看到真正销毁。

## 8. 解析器与链接器应分别负责什么

| 阶段 | 应保留/检查 | 本样本提供的证据 |
| --- | --- | --- |
| 文本与宏 | 参数替换、条件展开、变量引用、定义与调用位置 | 原始AEC、展开记录 |
| 类型化语义 | UnitRule/Resource/Sink/Transport/Handler分别引用，作用域明确 | 29条结构化规则 |
| 数量与分支 | 动态fromBin表达式、原始应用次数、双边chain | AEB资源段及成功/失败边 |
| 链接 | 注册组、父继承、同ID多provider、排除项、bin与容量 | sink绑定及运输父链；最终Unit装配仍需专门链接器 |
| 运行关联 | UnitRef、事务stamp、解除绑定与新创建边 | 连续实例记录 |

未知ID应保留为类型明确的未命名符号，而非编造源码名。缺少命名不等于缺少注册；“本案例未包含后继”与“整个二进制找不到后继”也要分开。本样本分别记录`includedInCase`与`existsInBinary`。

样本刻意保留未建模的控制、时序及事件字段边界，不能拿它重写ERZ或宣称已有完整编译器。

## 9. 与机器人对照的能力边界

| 层 | 抢劫手下 | V博士机器人 | 对新行为的含义 |
| --- | --- | --- | --- |
| UnitRule | 库存转载荷、目标接收、本地处理、回程和奖励 | 扣点创建、灾难计数、周边响应、生命周期 | 可定义资源协议与规则链 |
| Transport/寻址 | CarTraffic、道路及sink路径池 | 部分信号使用radial，机器人自身有原生移动 | 要选择支持相应寻址语义的handler |
| 原生控制器 | 道路车辆及Unit事件调度 | cRobot的寻敌、武器、回塔、战斗状态机 | 新脚本不会自动得到新的移动或武器AI |
| Property/注册 | 资源容量、bundle、接收sink及player列 | 模拟Unit、非模拟控制器、目标动作列 | 规则之外仍有必要的链接依赖 |

机器人喷火还通过原生`RunUnitPlayerRuleID(0E142BBE)`进入目标player列，再映射到`33CBC9FD`。这与“全部行为都是ER2解释器自己实现”不同。静态接口已找到，武器调用的单独现场追踪尚待验证，详见机器人分析。

这为邮件机制提供设计约束：先区分分拣中心库存、在途载荷、目标接收/待处理状态、超时结果和车辆回收；再确认可用handler和接收协议。共享MailReturn sink默认不能代表“必须回原分拣中心”，该业务要求需要单独的寻址依据。

## 复跑与验证

```powershell
python probes/runtime/hero_villain_semantic_case.py --out docs/re/fixtures/unit-rule-robber-case-20261128.json
python -m unittest discover -s probes/runtime -p 'test_hero_villain_*.py'
```

本轮20项Python测试通过，含5项新语义契约检查；10条有原文的案例规则在已支持的资源、动态读写、应用次数、分支和运输字段上均与晚版AEB一致。没有因此宣称未建模字段也已等价。本轮为离线分析，没有新挂探针、部署包或启动游戏。
