# 英雄恶棍静态补充：医疗资格、运输阶段与生命周期

2026-11-28。只读静态研究；不启动游戏、不部署、不修正原版可疑分支。

## 医疗控制位 25 的读写闭包

对主 AEB `tmp/rule-main-287520926.bin` 的 28,441 条 UnitRule 扫描局部控制块，bit25 共命中 23 条：3 条置位、2 条测试、18 条清位。使用 `probes/runtime/hero_villain_control25.py` 复跑，结果 `tmp/hero-villain-language-20261128/control-and-transports.json` 同时保留资源前缀和偏移。

| 操作 | Rule ID | 资源关联 |
| --- | --- | --- |
| 置位 | `767EB077`、`11529A3B` | 本地 Injury `05F62454` 1→1；第二范围对 `789CB03C` 0→1，后者还有 `A34E9EB1` 0→1 |
| 置位 | `75E7AFEE` | 本地 `5081BA12` 1→1、Ambulance `E3101F25` is0，并对第二范围 `789CB03C` 0→1 |
| 测试 true | `09E9B9E6`、`2F042ABA` | 本地 Injury 1→1；第二范围 `789CB03C` 1→1，分别检查 `A34E9EB1` 为0或1 |
| 清位 | `F228BED7/0E86352C/CB192491/09ED70C7/1207BB9C/8F2FF6C1/4F3CB9A6/A41679A6/959F2975/429D4DF0/CAFFA774` | 本地 Injury is0 |
| 清位 | `43A6AE19` | 本地 Ambulance 1→1 |
| 清位 | `F34F9687/73DBCEC3/81A4EEB3/8AF56C05` | 本地 Ambulance 1→0，事务/其它第二范围的 Ambulance 0→1；部分带 FromTradingConnection 条件 |
| 清位 | `D59BAFB2/0B845C75` | 专用资源清理路径，保留未命名 ID 与动态输入 |

因此 bit25 与“有伤者、等待医疗响应；响应者到达或伤者清空后撤销资格”的机制一致，不是无来源的神秘标记。此处第二范围需结合每条规则 flags 确定事务/邻居，不能只凭资源段名命名。bit25 的**正式枚举名尚未恢复**；没有将推断名字写回词典。

超人医疗 sink 使用该控制位测试，同时 key resource 为 Ambulance，接收规则另检查事务 MaxisMan 与 Injury。因此 sink 的资格、救护响应占用、实际伤者数和超人的剩余 HealthOutreach 是四项不同条件。探针应同时记录它们，而非只抓全局 InjuryHealed。

## 超级车与 Reticulator 父链

三条父链均在本轮三包语料内闭合，无缺失项：

- MaxisMan_SuperCar `41EFC600:4FE3789B → 41EFC600:D73BA0EC → 48E0C600:905D2917`。最终 handler=`54ABDF8C`（CarTraffic），叶节点 speed 参数15、variation1。
- DrVu_SuperCar `41EFC600:A244C9FE → 41EFC600:40E257E5 → 40E0C600:66B91BDF → 48E0C600:03AD5796 → 48E0C600:305DC2AC`。最终 handler 同上，叶节点 speed15、variation1。
- MaxisMan_Reticulator `41EFC600:5E7B19C8 → 48E0C600:D5930138`。handler=`8136C3AA`；原文派遣与回程显式使用 Helicopter，叶节点 speed20。

这些是模拟参数和继承证据，不是游戏内实测米/秒或道路可达保证。非模拟镜像、模型和路径过滤仍是额外资源层。

## switchTo 与 or、repeat 的执行含义

`GB/GetInitialDestinations__2.c`（开发版地址 `0xB6D3E0`）从 rule.mTransportOps 读取12字节操作：目的地/动作 ID 与 mLife 两个 float。负 life.x 的条目并入当前目的地候选；遇到后续非负 life.x 的条目形成阶段边界，并在该条目的 life.x..life.y 范围采样当前阶段的 mLife。候选 ID 经 IndexFromSinkEntryID 转为运行期 sink entry 索引。

`GB/GetNextDestinations.c` (`0xB6D540`) 在下一阶段累加 life 时限；特殊 op0 销毁事务、op1 revert、op2 将 current/next 操作回到头。不能把全部 TransportOp.id 当 sink；0/1/2 是协议控制操作。

`SC/cTransportVehicle/SimVehicles.c:563` 当 `transInfo.mAge > mLife` 时调用 FindNextDestination；`SC/cTransportTraffic/FindNextDestination.c` 再调用上述 GetNextDestinations，选有可用 path pool 容量的目的地。`UpdateDestination.c` 检查候选路径距离场及 sticky destination。

所以 `-switchTo X 30` 的30进入运输目的地阶段的寿命门槛，**不是规则链延时、也不是道路距离阈值**。mAge 的具体更新时间基准、游戏速度缩放和某一 handler 的重置时机，需要按 handler 或运行期验证；不直接称其为30墙钟秒。`-or` 是当前阶段候选集合，`-switchTo` 则形成后续阶段，两者不等价。

## 生命周期及恢复路径

原文以早期 AEC 为依据（文件前缀 `HeroesAndVillains-Scripts_257365692_`）：

| 流程 | 原文及机制 |
| --- | --- |
| 创建/拆除模块 | `8C487CB7` 的 HeroVillain_CreateDestroy 宏消费 Unlocked 并增加 Built；拆除反向操作；恶棍模块拆除还检查现有 VillainPoints 决定重锁。Sandbox 有独立路径 |
| 开关模块 | `3F4FFDFA/570CB3C5/3EF3DF2D/A3369E07` 的 Switch 以 OpenForBusiness 分支更新 local/connected Built；创建后 timeTrigger 只用于初始化，并不取代真实开关事件挂载 |
| 本部离城 | `8C487CB7`：本部 Built=0时消费事务角色身份并清 Out；本部仍在则尝试 Reticulator/普通车返家，不可达时设置 Escape 并清 Out |
| 超人逃逸恢复 | `2EC2F2F2` 每 SixGameHours 消耗一个 MaxisMan_Escape，清到0后恢复本地 MaxisMan，避免永久丢失 |
| V 博士逃逸恢复 | `573AD901` 对 DrVu_Escape 做同类周期恢复，并发 DrVuEscaped UI 事件 |
| V 博士被捕 | `573AD901` 的 FightMaxisMan_Lose 消耗本地 DrVu，向超人事务加入 DrVu_Imprisoned，增加 DrVu_Out；后续清手下并让超人返家 |
| 监禁与释放 | 超人本部/车库/Reticulator 的返程接收监禁载荷；`2EC2F2F2` 每 GameDay 消耗本地监禁量，归零时减少全局监禁与 DrVu_Out，填充 DrVu_Escape；关本部也触发处理 |
| 机器人创建 | `A3369E07` 需 DisasterActiveRobot=0且扣2500 VillainPoints，经成功动作创建 DrVu_RoboTank；`2389E3E2` 创建规则登记 DisasterActive/DisasterActiveRobot，离开规则撤销 |
| 机器人攻击表现 | RobotKills 发 radial DisasterMode 事务给原生目标 sink，目标规则发 thought/UI 与 Evacuation 事件。战斗、图形与移动仍需相应 handler/Unit 实现，UnitRule 不实现任意AI |

这些覆盖源文分支，不声称每一事件挂载和真实游戏状态都已触发。已知原文的恶棍返家失败边指向 HeroLeave_TriggerEscaped，晚版 AEB 也保留此跨角色目标；静态分析不得顺手改成 VillainLeave。

## 事务身份：重定向是显式关联边

`GB/cEcoGame/DoRedirectTransaction.c` 中更换 TransportEntry 后会调用 `cSlotArrayRefBase::InvalidateSlotRefs(&mTransactions,slot)`。因此同一个故事任务在模式变化时，slot引用 stamp 可改变。运行探针不能只按slot拼整段，也不能要求stamp始终不变；应记录redirect前后身份并建立显式关联。

`ScheduleTransactionOp.c` 将 transaction stamp 和 source Unit stamp一起写入延后操作；`RunTransactionOps.c` 运行前核对事务stamp，对redirect还核对Unit stamp，源楼已失效时以unitSlot=-1处理。这是引擎避免过期引用的机制，也应成为探针关联的约束。

本分支最初未确认零售EXE中 stamps vector 的具体偏移。随后根研究以受支持零售PE的原始字节、RefFromTransactionSlot、ScheduleTransactionOp 和 DoRedirectTransaction 的反汇编确认：transaction stamps vector=game+165C、Unit stamps vector=game+584、transaction slots=game+166C、stride=C8、bound transaction=Unit+358。证据保存在 `tmp/hero-villain-language-20261128/retail-probe-contract/`。运行期探针使用这些零售证据，不套用开发版地址。

## 静态与动态的边界

已查清：bit25读写记录及其资源条件、超级车/Reticulator模拟父链、目的地阶段的寿命机制、源文生命周期、redirect stamp变化的必要性。

仍未知：bit25正式枚举名、全部特殊资源正式命名、mAge在各handler的准确计时基准、每种失败恢复分支的运行可达性。零售stamp偏移已由后续字节证据补齐，但尚无本轮实机校验。本轮不把这些未知伪装成已完成，也不要求在游戏里先猜后改；运行期应针对它们保留原始字段与身份。
