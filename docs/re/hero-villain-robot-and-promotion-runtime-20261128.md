# V 博士机器人事件与同期工业推广：静态接线及实机记录

2026-11-28。用户手动点击一次实验室机器人按钮，未主动派超人。用户另明确确认本轮画面中看到了机器人攻击建筑。本文区分画面确认、UnitRule运行记录与原生代码静态证据。

## 采集身份与结束依据

零售进程PID12516，EXE SHA-256=`2b0aff527baa3aa536aca6c68332c208d1dbd904695f0f985d17d56b128d48ab`；game=`21F41F30`。实验室UnitRef=`(309,6)`，EntryID=`8741CA5F`。采集前global DisasterActive、DisasterActiveRobot、DrVu_Robot均0，VillainPoints6000。

原始目录：`tmp/hero-villain-live-20261128-12516-robot-01/`。`agent-as-armed.js`与status中的agent哈希相符，保存的是本轮实际运行代码；随后修正的源文件不是本轮运行版本。

共314条：eligibility136、execution99、queued48、native redirect21、native destroy10；0读取错误、0丢失、0无效身份行。脚本已卸载、session已detach。未修改游戏包、存档，未主动执行游戏函数。

本轮首版自动结束检查把已观察的DrVu角色事务也计入activeSignals，因而机器人结束后仍在等待本人推广事务。未重启探针：保留连续记录，核对机器人离场、两套退出规则、三项global清零，以及超过60个模拟tick的稳定快照；另用只读内存扫描确认没有正数DisasterMode在途载荷，然后通过stop文件停止。

因此status如实为`operator-stop`，不是`observed-states-settled`。停止证据保存在`robot-stop-evidence.json`；`remaining-signal-classification.json`说明当时剩余角色事务是DrVu。后续实现已把机器人结束信号限定为DisasterMode，后台推广不会再阻挡机器人事件结束；该修正在测试与离线预检通过，尚未用第二次机器人事件验收。

## 创建与退出的运行闭包

| 原始序号 / tick | 规则与实例 | 实际净变化 |
| --- | --- | --- |
| 13 / 7274 | `VillainLab_SendRobot`=`645CE8A4`，实验室309 | global VillainPoints6000→3500 |
| 21 / 7274 | `VillainLab_RobotOnCreate`=`D94E3209`，机器人459 | global DrVu_Robot0→1 |
| 28 / 7275 | `RobotDisaster_DisasterActive`=`6BA42BBE`，机器人459 | global DisasterActive0→1、DisasterActiveRobot0→1 |
| 多次 / 7285起 | `RobotDisaster_RobotKills`=`CC328F36`，机器人459 | 共9次execution；不能据此称为9栋被摧毁建筑 |
| 171 / 7370 | `RobotDisaster_RobotLeaves`=`8DECF497`，机器人459 | DisasterActive1→0、DisasterActiveRobot1→0 |
| 173 / 7370 | `VillainLab_RobotDestroy`=`6EB9B8C4`，机器人459 | DrVu_Robot1→0 |

机器人UnitRef=`(459,3)`、EntryID=`919112A7`。7274到7370为96个模拟tick，不换算为96墙钟秒或游戏分钟。后续快照没有活动机器人，三项global持续0；tick7526只读检查DisasterMode在途事务为空。

创建后还运行本轮未命名的`CF6A7344`等规则，保留ID，不猜正式名字。

## 这些规则如何被接入

源文：`HeroesAndVillains-Scripts_257365692_A3369E07.aec`及`..._2389E3E2.aec`。本轮关键规则ID均存在于晚版332条H&V规则中。

- `VillainLab_SendRobot`先要求global DisasterActiveRobot is0，再消费`${VuBot_VillainPointsNeeded}`=2500；成功边同时创建`DrVu_RoboTank (0,3,0)`并转入CheckRelocks。
- 模拟Unit `41EFC000:919112A7`引用非模拟Unit `41F0C000:919112A7`，以及bundle `CAE8FC65`、`2389E3E2`、`919112A7`。同名ID在Unit、bundle、sink等表中必须保留类型。
- bundle `41EFC700:919112A7`在创建事件列`08327D49`挂D94E3209、移除列`08327D4D`挂6EB9B8C4；提供MaxisMan接收bin及迎战sink。
- bundle `41EFC700:2389E3E2`常态列`08080D58`挂6BA42BBE与CC328F36，移除列挂8DECF497。因此创建标记与灾难标记是不同挂载、不同清理路径。
- RobotKills按`${TenGameMinutes}`执行，向radial事务放入DisasterMode，发送到RobotTarget系列sink，并在成功时创建PanicMarker。源注释写“Every20minutes”，实际rate引用TenGameMinutes；分析器应以指令值为准，不能把注释当时序契约。
- 源目的地列表把RobotTargetRW1写了两次、未列RW2。这是原始数据，预编译器/格式化器不能擅自去重或修正。
- RobotTarget_R/C/I规则发送thought/UI并chain到Evacuation_BeginDisasterEvacuation。这段周边响应不等于机器人武器造成的实际伤害。

## 原生状态机与脚本的边界

开发版反编译`docs/source-code/SimCity-dev-ida.c`提供静态解释，不能直接把开发版地址用于零售挂钩。摘录与文件哈希存于`robot-native-static-evidence.json`。

`SC::cRobot`的更新switch包含出现、去道路、游荡、寻敌、自毁、沿路移动、到目标、喷火、导弹、回塔、与超人战斗、消失及完成状态。`SetupSeekingTarget`以随机数选择喷火或导弹；`UpdateBurningTarget`维护火焰特效与目标引用；`SetupDisappearing`创建VuBot_Teleport_Out特效。这些不是由上述ER2规则实现的完整移动AI。

更直接的脚本接口位于`UpdateBurningTarget`：对当前目标调用`RunUnitPlayerRuleID(...,236202942)`，即player action/property列`0E142BBE`。主模拟注册该列；原版fire bundle `40E0C700:0D19711A`把它映射到UnitRule `33CBC9FD`。离线AEB可解出其local资源及两个读取剩余容量的动态写入，保存在`fire-rule-static.json`。

这说明存在一条明确的“原生武器状态→目标player规则列→目标UnitRule”的调用接口。**本轮未单独选择33CBC9FD，故没有把该武器调用标记为本轮实机已捕获。** 用户看见实际攻击是单独的视觉确认；周期RobotKills也不能补作这条调用的证据。后续探针配置已补入33CBC9FD及四个相关原始资源ID，静态/预检通过，等待有针对性的下一轮验证。

对开发新机制的意义：UnitRule能够安排资源、接收协议与原生事件，移动及动作表现仍需匹配已有handler/controller，或另实现原生能力。把创建机器人这几条ER2复制出来，不会自行生成新的武器AI。

## 同期被动捕获的工业推广

同一事务 `(2046,12)`携带DrVu，在以下目标执行`DrVu_ArriveAtHighTech → DrVu_HighTechReward_Profit → DrVu_HighTechTarget_Resend`：

| tick | 目标Unit slot | local ProfitToken |
| --- | --- | --- |
| 7265 | 128 | 294→384 |
| 7294 | 301 | 60→150 |
| 7340 | 82 | 90→180 |
| 7378 | 298 | 120→210 |
| 7420 | 124 | 60→150 |
| 7471 | 511 | 120→210 |

每次目标DrVu_HighTechTarget1→0，每站ProfitToken净增90。不要把ProfitToken直接称为市库收入、税收或已经兑换的现金。高级奖励分支存在eligibility拒绝，未执行，不能以车库当前已建成就认定在途载荷具备该加成。

tick7515，车库538执行`VillainGarage_DrVuReturn`消费agent DrVu1→0，随后SendToBase使global DrVu_Out1→0。这段在途身份、连续访问和车库接收已捕获；起始出发发生在本轮窗口前，不声称已经实测了随机出发的分布或固定出发时刻。

本次事实与用户工业访问截图一致，也说明被动监听能捕获推广活动；无需用户猜测时刻手动配合。

## 验证边界

当前JS测试13/13、Python H&V测试15/15；包含城市隔离、机器人原生关联规则选择、普通角色事务不阻挡机器人结束、缺失global不当作0、退出规则不全/实体仍在/信号未收尾时不能结束。后续配置离线预检通过。

实机通过：按钮扣点、机器人创建/周期规则/退出清理、用户看见建筑攻击、被动工业推广连续访问及车库回收。未覆盖：实际武器目标player调用的运行追踪、逐栋伤害计量、超人迎战和机器人自毁等其它分支。静态发现及配置补充与本轮运行证据分别保留。
