# 英雄恶棍首次定向运行记录

2026-11-28。用户已自行启动游戏、发展新城市，并分别确认点击一次“派出邪恶手下”和一次“打击犯罪”。没有启动/关闭游戏、换包、改存档、修改规则或代替用户点击。仅定位读取与受控原生观察。

## 当前城市身份与建筑

- PID：12516。
- EXE SHA-256：`2b0aff527baa3aa536aca6c68332c208d1dbd904695f0f985d17d56b128d48ab`。
- 渲染中的 EcoGame：`0x21F41F30`；通过已有 `asset_watch.discover_game` 的 GraphicsGame→Game 关系选择。
- 初始 tick=2723，连续两次外部读取的实例slot/stamp/Unit ID相同；本轮最后重新核对渲染器仍绑定同一Game。

| 实例 | UnitEntry ID | slot | stamp |
| --- | --- | ---: | ---: |
| Maxis超人本部 | F9CF2544 | 327 | 2 |
| 超人车库 | EEE2131C | 188 | 4 |
| Reticulator | 72DEA62B | 130 | 4 |
| V博士本部 | AFA6EB12 | 344 | 4 |
| V博士车库 | BB488695 | 538 | 12 |
| V博士实验室 | 8741CA5F | 309 | 6 |

后两模块在本轮结束的读取中确认存在；初始定位只看到两本部及两个超人模块，不能把后来的状态倒填到初始快照。定位探针 `probes/runtime/hero_villain_locate.py` 复用原有只读进程Reader、城市选择与vector验证，并核对运行期UnitEntry索引表和前后stamp。

初始本部DrVuHenchman=29，超人MaxisMan=0、全局Out=1且OutToNeedsAmbulance=1。待第一轮结束时超人已归还，再安排打击犯罪。全局HeroPoints=2147483647/2147483647、VillainPoints=6000/6000；因此本轮不能用积分净增长判断行为成功。

## 原生接入与记录完整性

先做5秒入口检查，再进行三个受界定窗口：

| 窗口目录后缀 | 记录数 | 读取/脚本错误 | dropped | 卸载/分离 |
| --- | ---: | ---: | ---: | --- |
| vu-send-01 | 156 | 0 | 0 | 均成功 |
| maxis-crime-01 | 283 | 0 | 0 | 均成功 |
| maxis-crime-01-tail | 101 | 0 | 0 | 均成功 |

总计540条；资格判断316、执行201、事务操作排队12、原生redirect边界11。资格判断包括运输预检，不能当作316次实际行动。旧版agent的transactionOp.matched按返回frame计数，队列事件会返回null，所以该channel计数为0；上述12来自实际trace事件，不以旧channel.matched推导。该计数口径已在后续agent修正。

全部窗口在 `tmp/hero-villain-live-20261128-12516-*`。各窗口的status/config记录agent SHA、EXE与离线参考AEB身份；trace同时保留loadedRuleResourceKey。观察到H&V抽象资源 `08068AE9:40800201:8A65F150`，但没有捕获其首次加载的最终package来源，不冒充已证明获胜包路径。

首个5秒窗口只有非目标native命中，没有匹配H&V事件；它只验证安装、入口校验和清理，后面的540条才验证了实际规则对象和快照结构。没有从“挂钩成功”推导“规则行为已验证”。

## V博士手下派遣：应用次数是批量数量

用户点击对应tick3069，本部slot344的 `VillainBase_SendHenchmen` (`2CDC7BFA`) 通过并执行。此时手下已由自动生成从初始29增至34；模块标记均为1，DrVuHenchman_Max为100。

| 派遣类型 | 原生应用次数 |
| --- | ---: |
| CriminalArsonist | 1 |
| CriminalShoplifter | 11 |
| CriminalRobber | 8 |
| CriminalMugger | 6 |
| CriminalMurderer | 5 |
| CriminalTaxEvader | 1 |
| CriminalEmbezzler | 2 |
| 合计 | 34 |

观察到本地DrVuHenchman/Criminal按上述数量逐段扣减34→0，全局Villain_HenchmenSent从0→34；入口先把CriminalHome与本地CriminalsAtLarge从0写到34。这证明实际执行了批量派遣规则，不单凭UI文字推断成功。它不单独证明34辆车、34次犯罪成功或34人全部返家。

后续全局Villain_HenchmenSent回到0也不能证明全员返家：原文返回规则会清空这个全局计数；应结合CriminalHome、返回事务和逐人资源继续判断。

同窗口的ConvertToHenchmen与E2/E3技能事务是自动机制，和用户点击分开记录。Convert链实际用Temp统计现存手下、按概率位选择犯罪类型，再增加对应本地资源和全局CriminalsAtLarge，最后清Temp。纯条件/路由规则可成功执行而applyCount=0，不应把这些记录一律判作没运行。

## V博士自动访问工厂：独立于此次手下点击

另观察事务 `(slot107,stamp82)` 访问现场slot88、194、244等：

- DrVu_ArriveAtHighTech消费目标楼DrVu_HighTechTarget 1→0。
- Profit规则applyCount=90，现场ProfitToken例为66→156、42→132、30→120。
- 超级车奖励规则连续原生拒绝。对应事务内Villain_Garage_Built=0，即使此时本部/全局车库标记已为1，也不能把在途普通车当成已升级的超级车。
- 原生redirect边界保留事务stamp82；没有更换TransportEntry时不需要stamp变化。

这在运行期区分了“城市或本部的当前模块状态”与“本次事务携带的能力标记”。没有把新增车库状态追溯赋给已经出勤的事务。

## Maxis超人打击犯罪：现场扣资源、事务累积成果

用户点击对应tick3133，车库slot188依次执行召唤、Cost、Send、创建任务规则。Cost原生调用前后观察到：Simoleons `688290→687290`，ExpenseHour1 `0→1000`，ExpenseHourTotal `9500→10500`；随后Out与OutToCrimeInProgress `0→1`。

同一任务身份 `(slot580,stamp88)` 后续对应：

| tick | 现场slot | 捕获到的具体规则 | PoliceOutreach | 事务Criminal |
| --- | ---: | --- | --- | --- |
| 3135 | 396 | Capture_CriminalShoplifter | 8→7 | 0→1 |
| 3145 | 110 | Capture_CriminalShoplifter | 7→6 | 1→2 |
| 3155 | 539 | Capture_CriminalEmbezzler | 6→5 | 2→3 |
| 3165 | 210 | Capture_CriminalRobber | 5→4 | 3→4 |
| 两窗口空窗 | 未捕获 | 具体规则日志缺失 | 之后为3 | 之后为5 |
| 3193 | 160 | Capture_CriminalMurderer | 3→2 | 5→6 |

直接捕获的抓捕调用同时减少现场Criminal与具体类型、增加事务具体类型/Criminal/CriminalsArrested、增加全局CriminalsArrested并减少CriminalsAtLarge；后继单独增加MaxisMan_CriminalsArrested。全城其它警务也在活动，不能把全局端点差额全部归给超人；上表使用同一native调用边界内的变化。

两段窗口切换时有无hook空窗。stamp/载荷前后支持该任务累计到6，但只有5次具体抓捕的直接规则记录。不能把它写成六个现场全程连续捕获。

## 返家分支与满积分失败

tick3212，超人到达slot125时没有可捕获罪犯，执行 `Crime_FailToFindCrime → ReturnMaxisMan`；当时事务携带6名罪犯、剩余PoliceOutreach=2。

tick3226，返回车库slot188，执行 `HeroGarage_MaxisManReturn`、追踪统计转移、`SendToBase`。积分转移 `EmptyHeroPoints` 与按罪犯换积分 `EmptyHeroPoints_FromCriminals` 均原生拒绝，而后续chain继续进行；全局积分早已满仓是与这些失败一致的已知条件，若需唯一原因仍应读有效运算和完整约束。没有因一条奖励规则失败就停止整个返家链。

本次未捕获监狱接收规则；返家事务仍带6个Criminal，因此只报告抓捕与返家，不报告“六人已入狱”。现场目标已被其它警察处理等情形与Crime=0相容，但本轮不据此指定哪辆警车抢先处理。

本轮结束的另一次状态读取为tick3254、Out=1；它不推翻3226的返家记录，但此状态窗口没有对应新出勤入口，不能擅自解释为同一任务未返或用户又点了一次。

## 实机暴露的探针缺口及修正

旧agent生命周期筛选只保留事务中MaxisMan/DrVu为正的情况。返回规则先消费角色身份，再销毁剩余事务，因此最终destroy可能被筛掉。这轮没有销毁匹配记录，不能据此报告事务没有销毁或剩余罪犯一定如何处理。

已修正：对相关规则实际绑定且stamp稳定的事务建立watch集合；之后即使角色载荷归零，仍追同一slot/stamp的redirect与destroy，并在模式变化时显式桥接新stamp。新增真实场景契约模拟测试“身份先被消费，销毁仍应可见”通过。JS共6项通过。修正后的agent尚未在本轮已结束窗口中运行，不能反向补写旧trace缺失事件；下轮应专门验证最终清理。

另一个范围限制是批量手下创建时unit并不持续绑定每个新事务；现有actor正值筛选不能完整建立34名手下的出生/返家谱系。后续应增加受校验的创建边界或使用创建者UnitRef过滤，而非把全城所有Criminal或当前source=博士本部的交通都归为这次手下。

全部采集已卸载并分离；游戏仍由用户控制。本报告是首次机制探测，不是全部英雄恶棍功能或每种失败组合的运行验收。
