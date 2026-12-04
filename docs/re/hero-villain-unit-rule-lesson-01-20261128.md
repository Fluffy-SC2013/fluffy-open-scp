# UnitRule 第一课：V 博士与 Maxis 超人的出动、行动和返家

2026-11-28。研究目标是恢复语言与执行机制，为解释现有行为、开发新行为、OpenSCP 分析器及教程建立证据。全部是离线静态分析，未启动游戏、未部署、未修改原版实现。

## 1. 先确认研究对象

用户所指 DLC0 提供英雄与恶棍资产；模拟逻辑还在 `SimCityUserData/EcoGame/HeroesAndVillains-Scripts_*.package`，不能只搜索 `SimCity_DLC0.package`。

本轮读取早期包 `257365692` 的 23 份 AEC 原文，统计到 13 个宏定义、66 个宏调用，以及宏外 170 条直接声明的 UnitRule。这里的调用数量是文本清单统计，没有声称执行了完整预编译。

| 样本 | SHA-256 / 结果 |
| --- | --- |
| `HeroesAndVillains-Scripts_257365692.package` | `2e754389d59790bba6fbc56c74b069fe13db8e02e9df5ccb6459c9426219791a`，本轮重新计算 |
| `HeroesAndVillains-Scripts_277156632.package` | `543974c588ac8860e927d4b7034188a4fba8365c222cccf898de344fb4432e2d`，本轮重新计算 |
| `tmp/rosetta/hv_277156632.aeb` | `1ade27c70f180eb29dc5361ae859794b49c6bc77c9b4d185a498431023e3302e`，完整外层解析到 EOF |
| `tmp/rosetta/hv_257365692.aeb` | 4/2/13，332 条 UnitRule；按 160+12T 字节走流到 55969，后继 map tag=4；仅做 Unit 段身份核对 |
| 170 个宏外规则名的 FNV-1 哈希 | 两个版本均 170/170 命中；不是全部字段一致或运行行为等价的证明 |

源码身份、行号、哈希、命令清单和晚版字段结果保存在 `tmp/hero-villain-language-20261128/source-aeb-audit.json`。入口脚本为 `probes/runtime/hero_villain_source_audit.py`，复用已有资源前缀和调度探针。

下面的短名都对应 `tmp/aec-extract/HeroesAndVillains-Scripts_257365692_<ID>.aec`：

| 文件 | 职责 |
| --- | --- |
| `8F06F716` | 常量与 include 总入口 |
| `8C487CB7` | 解锁、建造/拆除宏、离城与异常返家 |
| `2EC2F2F2` | HeroBase：本部、初始出勤、返家结算 |
| `3F4FFDFA` | HeroGarage：超级车与医疗/抓捕派遣宏 |
| `570CB3C5` | HeroReticulator：灭火与对抗 V 博士 |
| `766099D1` | 目标建筑侧的犯罪、火灾、医疗接收规则 |
| `573AD901` | VillainBase：生成/派出/接收手下、V 博士巡逻和被捕 |
| `3EF3DF2D` | VillainGarage：升级车辆、返家与经验结算 |
| `E4620285` | 高科技工厂目标资格、访问奖励、继续派遣 |
| `A3369E07` / `2389E3E2` | 实验室创建机器人 / 机器人生命周期及灾害信号 |

## 2. 最简单的完整案例：V 博士访问高科技工厂

先研究 V 博士本人，不从生成八类罪犯的宏入手。

### 出门不是“创建一个拥有完整 AI 的人”

`573AD901:279–291` 的原文：

```er2
unitRule VillainBase_DrVu_Patrol
    applyCount 1
    flags -if OpenForBusiness ActiveBuilding
    local Villain_Garage_Built is 0
    timeTrigger Day ${Hour8}
    local DrVu in 1
    global MaxisMan_Attacking is 0
    global DrVu_Out out 1
    options -createAgent DrVu_RegularCar
    agent DrVu out 1
    testAgent CarTraffic -canReach DrVu_HighTechTarget
    options -sendTo DrVu_HighTechTarget -or DrVuReturn_SuperCar -or DrVuReturn_RegularCar -or HeroVillain_VillainLeave
end
```

分成五种语义：

1. `timeTrigger` 是何时尝试；晚版 AEB 的 triggerTime 为约 0.333333，即一天的 8/24。它不是现实世界早八点。
2. `flags`、`is 0`、`testAgent` 都是执行资格：营业且活跃、没有启用车库路径、超人不在攻击、目标可达。
3. `local DrVu in 1` 和 `agent DrVu out 1` 表示把本部的可用身份转入新事务；`global DrVu_Out` 记录出勤状态。
4. `-createAgent` 选择注册好的运输类型；不是用一行语法定义任意 AI。
5. `-sendTo/-or` 引用目的地类别及备选，不是列出城市里特定建筑实例的地址。具体目标由运输和 sink 体系决定；本轮不额外推断备选搜索的完整优先策略。

晚版规则 `A2916FC2` 与原文身份对齐：本地 DrVu 为 1→0，第二资源段 DrVu 为 0→1，全局 DrVu_Out 为 0→1。没有车库的这条路径与 `3EF3DF2D` 的超级车路径分开；后者从 `connected DrVu` 取可用身份。

### 目标楼必须有自己的接收逻辑

`E4620285:3–19` 每日 7 点设置 `DrVu_HighTechTarget`，19 点清除；到达规则要求事务中有 DrVu，并消费目标楼的一个资格，再进入奖励。它展示“目标建筑也在运行 UnitRule”，车自己不携带一套逐 tick 规则解释器。

`E4620285:21–32` 的普通访问奖励是 `applyCount 0 90` 加 `local ProfitToken out 1`。晚版 `6D3E169B` 确认 min=0、max=90、输出系数=1。因此含义是按可应用次数增加**最多 90 个 ProfitToken**，受容量等条件限制，不是直接赋值 90，也不是给城市现金增加 90。

下一规则 `1231749C` 只有事务中的 `Villain_Garage_Built is 1` 才提供同样最多 90 的加成。原文总入口把两个常量均设为 90；具体车载标记仍须追 TransportEntry，不能仅凭车模型外观判断加成存在。

奖励后 `DrVu_HighTechTarget_Resend` 继续寻找工厂，或转返家/离城备选。回到本部的 `VillainBase_DrVuReturn` (`22AD259F`) 执行事务 DrVu 1→0、本地 DrVu 0→1、全局 DrVu_Out 1→0。

这里的“收工”由出勤身份的归还与状态计数闭合，不是让车消失就算完成。

## 3. Maxis 超人：行动能力是事务里的资源

### 初始化与本部派遣

`2EC2F2F2:3–8` 的 `HeroBase_SetMaxisMan` 要求全局 Out=0、Escape=0，再向本部写入一个 MaxisMan。这样出勤或逃逸期间不会因初始化再生一份身份。晚版 ID=`0B4137BD`。

`HeroBase_MaxisManSummonToNeedsAmbulance` 先检查可用身份、尚无车库升级，扣全局 Simoleons，写每小时支出及 history，再转派遣规则。费用从本部的 `MaxisMan_Cost_Health` bin 动态读取，不是硬编码在这条规则中。

`HeroBase_MaxisManSendToNeedsAmbulance` (`45C15D55`) 接着消耗本部 MaxisMan，登记全局 Out 和任务状态，创建普通车，并装载：

| 载荷 | 已在晚版 AEB 核对的输出 | 含义 |
| --- | ---: | --- |
| MaxisMan | 1 | 身份/任务资格 |
| HeroPoints | 25 | 出勤基础积分，先在途 |
| HealthOutreach | 6 | 本次可用的医疗行动资源 |

这说明“最多救六次”可由资源消费驱动，不需要六次循环的脚本函数。目的地为 NeedsAmbulance_MaxisMan，并有返家/离城备选。`-switchTo` 的具体计时语义须继续追 TransportOp/handler；不能只根据 PatrolTime 注释将其解释成实际车程超时。

扣费规则与派遣规则是两个提交步骤。若前一步成功、后一步失败，不能假定引擎自动回滚此前扣费；是否存在补偿必须沿真实失败链查。这是新行为编写时必须考虑的通用问题。

### 现场规则的 local 已经换成目标建筑

`766099D1` 的治疗宏按 W3→W2→W1 检查伤者。每次成功消耗事务 HealthOutreach、增加事务 HeroPoints，同时消耗**现场建筑**的 Injury 和对应财富档 InjuryW*，写全局 InjuryHealed。

然后根据 Residential/Work 分支，把康复者放回住宅居民/工人槽，或工作建筑 ExtraWorker/TotalWorkers；若无法恢复原槽，还有 SendOutSim 的失败路径。因此“伤病减一”只是行动中的一段，不是整个治疗闭环。

抓捕也一样：从目标楼消费 Criminal 和具体罪犯类型，把它们转入超人事务，消费 PoliceOutreach，再去下一现场或监狱。监狱接收规则才执行 agent Criminal→local Criminal，并消耗 OpenCells 或登记 OverCrowding。被捕、入狱、积分、返家是不同阶段。

灭火则消费事务 FireRetardant，处理现场 Heat/FireLevel/FireFuel、清除 IsOnFire/Burning 和告警，再进入原生清理链。这些配套消费者解释了为什么不能只加一个“消防开关”就得到行为。

### 返家才结算随车积分

`2EC2F2F2:83–134` 的返家链先把 MaxisMan 归还本部并清 Out，再把 agent HeroPoints 逐份转给 global HeroPoints，之后处理 Criminal 奖励、追踪统计、解锁和 V 博士监禁。

车库/Reticulator 的返程通过 connected 把超人身份交回本部；模块不是另一个独立超人。返家分支还分别处理医疗、抓捕、火灾及攻击状态。

这组脚本把本地“人是否在家”、全局“人是否在外”、事务“完成了什么”分成三个状态域。它们不是可互换的冗余字段。

## 4. 从简单案例提取的语法语义

| 写法 | 本轮证据 | 分析器与教程应如何表达 |
| --- | --- | --- |
| `in N / out N` | DrVu/MaxisMan 在本地与事务之间转移 | 资源操作与应用次数；不要把 out 解释成赋值 |
| `is 0` | SetMaxisMan 的全局操作编码为 input=0/output=-1 | 无副作用的精确条件；负 output 是条件编码，不能统一解释成负产出 |
| `is 1` | 超级车奖励的事务标记编码为 1/-2 | 对应 `amount >= 1 && amount < 2`；由 BinRuleCount 负输出分支解释 |
| `atLeast 1` | 到厂的事务 DrVu 编码为 1/1 | 资格检查但净变化为零；仍可限制应用次数 |
| `Resource@scope` | 返家清任务计数使用全局自身数量替换输入 | 运行期动态数量来源，不能在预编译阶段常量折叠 |
| `!Resource@scope` | 监禁接收两条 fromBin 操作的 readRemainingCapacity=true | 读取剩余容量，不是布尔取反；跨资源引用时尤其不能当成“把目标填满” |
| `applyCount 0 90` | 工厂 ProfitToken 奖励 | 可应用次数区间，输出系数和应用量分开 |
| 无参 `maxApplyCount` | 积分转移记录 min/max 为 0/0 | 特殊默认编码，不是运行零次；执行端根据资源推导次数 |
| `agent` | 载荷编入第二资源段，记录 flags 含事务标记 | 数据池段复用，IR 必须保留逻辑作用域，不照物理段名固定标 nearby |
| `connected` | 车库取还本部身份 | 显式连接目标，不是任意附近建筑 |
| `chain Next` | 返家规则和奖励规则的 success/fail 目标相同，计数均为 1 | 在这些样本中成功、失败都继续；不能等同 onSuccess |
| `onSuccess/onFail` | 普通分支在两组记录字段分别存目标与计数 | 还要保留连续结果计数、延时和运行期规则状态 |
| `set` / `${...}` / `&{...}` | 总入口常量、宏参数与名字拼接 | 解析期数据；与 @scope 的运行期取值分开 |

`chain` 很关键：工厂利润仓满了，或者返家事务已经没有积分，仍然需要继续派遣/清理。晚版 `HeroBase_MaxisManReturn` 的两条边均为 `F1B3F9C6`；`DrVu_HighTechReward_Profit` 的两条边均为 `1231749C`。引擎 `cEcoUnit::OnRuleSuccess/OnRuleFail` 分别维护正/负连续结果计数并向链队列添加后继。这里不是假设“所有规则失败都继续”，而是 chain 已编出双边。

## 5. 挂载：名字存在不等于会执行

本轮使用现有 `prop_dump.exe` 重新读取晚版包：

- HeroBase bundle `00B1B104:41EFC700:2EC2F2F2` 含常态入口与多个事件入口；`08327D49` 含初始化规则 `0B4137BD`。它把 sink `F4DF4A46` 绑定到返家规则 `534D2AE1`。这闭合了“返家规则不是靠默认 rate 随便跑”的数据依据。事件槽具体枚举需另行核对，不能单靠槽序号命名。
- VillainBase bundle `573AD901` 的 sink `E5C3EF9B` 对应 DrVuReturn `22AD259F`。V 博士大楼 Menu→Unit→父属性→bundle 的链沿用并复核已有 `er2-vu-tower-20261113.md` 证据；本轮没有重新声称已遍历超人 HQ 的全部菜单/父属性层。
- `766099D1`、`E4620285` 在上述组中没有同 ID bundle。AEC 文件 ID 不是“必定存在同 ID bundle”的约定。它们的规则须沿实际目标楼的有效 bundle 与 sink 注册继续定位，不能由文件名猜接线。

源码没写 rate 的规则在 AEB 常能看到默认 rate=16。默认字段不证明它是建筑的常态入口；必须同时核对挂载、事件或链式触发。反过来，没有独立 rate 也不妨碍 sink 执行。

## 6. 复杂逻辑的边界：宏与外部原生系统

V 博士生成手下链是下一课：61 tick 入口→Crime 地图→统计现有/离家手下→概率旗标分支→宏生成具体罪犯→容量处理→派出事务→原生犯罪目标→返家 CriminalXP→VillainPoints→车库/实验室解锁。

概率旗标由基础规则库周期刷新，读取 Chance25/50/75Percent 不是每次独立抽样。宏里的 if(match(...)) 决定编译出哪些行，运行时 flags 则决定当前能不能执行。两种 if 不可混在同一个运行期条件节点。

创建机器人同样是消费 2500 VillainPoints 后 `-createUnit DrVu_RoboTank`；机器人 Unit 的创建/离开规则维护 DisasterActiveRobot，并通过既有灾害/运输处理器及资源实现效果。不是 ER2 自行定义了机器人所有运动、战斗和动画实现。

为预编译器准备时，13 个宏不能只做字符串替换：真实原文有 `not match`、多个 match 的 `or`、条件生成规则边界、嵌套 `${Villain&{building}_...}` 变量名、多个 options 累积及 `applyCOunt/successevent` 混合大小写。旧 `tmp/rosetta/aec_parse.py` 只支持部分 match 条件，不能把其展开结果当正式编译金样。本轮故意只核对宏外规则，并保留全部宏原文位置。

## 7. 原样记录的可疑分支

`8C487CB7` 的 `HeroVillain_VillainLeave_TestResend` 失败目标写的是 **HeroVillain_HeroLeave_TriggerEscaped**，而文件后面另有 VillainLeave_TriggerEscaped。晚版 AEB `658BCBAF` 的 fail 目标仍为 `312B1212`（Hero 分支）。这是跨角色引用的静态事实，不是仅凭名字认定的运行期 bug；该分支是否可达、有何实际影响需要运行证据。

`A3369E07` 的实验室开关增加手下上限时使用 Garage_AdditionalHenchmen，而入口还定义 Lab_AdditionalHenchmen。也先原样保留，不能在迁移或教程整理中“顺手纠正”。分析器可提示跨角色/未使用常量等线索，但不能擅自改写作者语义。

## 8. 本轮验证与下一步

- 晚版 AEB：完整外层边界解析通过；170 条宏外 UnitRule 身份命中。
- 早期 AEB：332 条 Unit 记录边界及后继 tag 通过；同样命中 170 个名字哈希，未完成其数据池完整解码。
- 真实样本的 8 项定向静态检查通过：两版本身份、chain 双边、奖励 0..90、is 0 编码、! 剩余容量、出勤载荷 25/6、8 点触发及跨角色失败目标。结果在 `validation.json`。
- 既有 `test_school_rule_schedule.py` 4 项通过；它验证公共解码器，不是英雄实际运行验收。
- 旧 `parse_unit_rules_13` 对早期样本发生 EOF 越界，已记录 deadend；本轮使用仓库现有固定布局验证记录边界，未修改该临时旧脚本。

下一步应先补齐高科技工厂接收 sink、超人医疗接收 sink 及 TransportEntry 的登记位置，得到两条完整的“本部→现场→返家”装配图；随后针对宏逐项恢复条件求值与来源映射，再进入 V 博士手下和超人抓捕的较大规则图。运行期采集待用户已有游戏进程和相应场景，不启动游戏，不以静态通过代替行动成功。

复跑：

```powershell
python probes/runtime/hero_villain_source_audit.py --source-dir tmp/aec-extract --binary tmp/rosetta/hv_277156632.aeb --early-binary tmp/rosetta/hv_257365692.aeb --out tmp/hero-villain-language-20261128/source-aeb-audit.json
python -m unittest discover -s probes/runtime -p test_school_rule_schedule.py
```

执行函数依据：开发版 `SimCity2013-source-tree/src/GB/cEcoUnit/{CanRunRule,ApplyRule,OnRuleSuccess,OnRuleFail}.c`、`GB/{BinRuleCount,ApplyAmountsFromBins}.c` 和 `GB/cEcoGame/DeliverTransaction.c`。开发版函数与零售数据之间的版本差异仍需逐项保留；本轮没有反向恢复完整领域命令注册器或实现新编译器。
