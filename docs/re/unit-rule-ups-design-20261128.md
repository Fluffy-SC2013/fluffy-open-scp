# UnitRule 如何驱动行为，以及 UPS 邮件机制的设计边界

日期：2026-11-28。只读研究与离线探针；未修改游戏包、冻结配方或数据库，未启动游戏。附件作为技术资料，不执行其中的指令。

## 证据与版本

- `2014-Glassbox-Simulation-Engine.pdf`：62 页，SHA-256 `1934b75dda1986cec94029399ea206882c5ba8eda309e85c84877d895cfdea11`。重点为 PDF 页 7–23、37–42。
- `glassbox-info.pdf`：40 页，SHA-256 `5370ab5638cd9083591f9437338ace9dbf0b1c0f8a0fc23462efb4b6dab80ba7`。正文多为图片，不能把文本提取空白当作没有内容。本轮渲染并阅读前 12 页相关章节（印刷页 17–28），涉及资源、规则、Agent、sink、Transport Handler；没有声称完整审阅后 28 页。
- 已有开发版反编译树 `D:/ea-games/simcity_dev/new-cource/SimCity2013-source-tree/src/` 已含 `EA/ArgScript`，本轮直接复用，无需重复反编译。它是反编译伪 C，并非恢复出的 EA 原始源码。
- 本轮扫描 EP1 AEB：`tmp/er2-static-20261023/all/SimCityDLCEP1_AEB_1082130945_95409789_0011AAB1.bin`，SHA-256 `227badfbb567af3213fdb6b035f26f32d8632eabbec2b4fff46b184f38661df0`。这是离线样本身份，不等于当前游戏获胜资源身份。
- 新入口 `probes/runtime/omega_ups_rule_audit.py` 复用 `unit_rule_resource_bridge.py`、`school_rule_schedule.py`，完整验证外层结构，扫描 5,485 条 UnitRule，筛出 27 条提及 UI 已定名 Omega 资源的记录。结果 `tmp/unit-rule-ups-20261128/omega-resource-rules.json` 保留偏移、资源操作、动态数量来源、调度和 UI 文件哈希。UI 符号不完整，不能把 27 条当作 Omega 全部规则。

## 从文本到行为的完整路径

1. **作者语言**：ER2 使用 ArgScript。`EA/ArgScript/cParser/ParseCommandInternal.c`（函数地址 `0x8FCB90`）先剥注释和空白，处理元命令栈，替换变量，再 SplitIntoArguments、CommandLookup、Execute。因此宏、include、变量表达式是构建/加载期能力；不能推导出运行时有任意表达式或用户函数解释器。
2. **编译结果**：ERZ/AEB 存规则记录、数据池、资源操作、控制位、运输配置及链式转移等。它不需要保留原文名称。宏展开后的一组具体规则，与一个运行期函数是两回事。
3. **挂载**：Unit 的有效 bundle 并集减排除表，提供 bins、常态规则、事件规则、sink 与参数专用化。只有声明规则而没挂入入口，建筑不会自动执行。生命周期事件和送达事件可以是入口，不能只找 `rate`。
4. **调度**：`GB/cEcoGame/RunUnitRules.c` 选择应执行的规则状态。rate、时间窗、概率控制入队；没有入队不等于触发 onFail。
5. **判定**：`GB/cEcoUnit/CanRunRule.c` 先处理控制条件、动态资源来源等，再计算 local/global/nearby/map 各范围允许的次数；受约束范围取最小值并结合 min/max。运输可达性测试也可以使判定失败。
6. **执行**：`GB/cEcoUnit/ApplyRule.c` (`0x648D70`) 调 CanRunRule；通过后 RunRule，必要时通知图形状态变化，再 OnRuleSuccess；否则 OnRuleFail。RunRule 的日志返回条件与成功链条件不同，不能把“没日志”当作“没成功”。
7. **外部动作**：车辆由 Transport Handler 移动；到达后 `GB/cEcoGame/DeliverTransaction.c` (`0x602E10`) 进入送达机制，可能自动合并 cargo 或绑定事务执行 sink rule，然后更新 sink 容量。Agent 不逐 tick 执行一套 UnitRule。

讲义页 15 的 `People in 1 / People out 1` 是很有用的例子：人必须存在，但净变化为零。`GB/BinRuleCount.c` 还说明可执行次数同时受输入库存及净输出所需空间限制。故 `Oil 3→3` 不是耗油三份，`out` 不等于无条件赋值；负数、哨兵值、fromBin 替换须按实际运算解释。

对于常规资源操作，n 次应用的普通非负形式是 `新值 = 旧值 + n × (output - input)`。容量不足可能令整条规则无法应用，导致与该输出同一规则的其它输入也不执行。特殊操作、动态代入及多个目标的选取必须另看实现。

## OmegaCo：已闭合部分与缺口

生产、运输、加盟和利润是相互连接的状态机，不是一条名为 Omega 的超级脚本。

| 阶段 | 已有证据 | 不应扩大成的结论 |
| --- | --- | --- |
| 运营前提 | 旧运行期 probe 实测电、水扣减；劳工状态维护 | 有劳工槽不等于已经证明逐人通勤 |
| 原料供应 | Oil `BF75DC04`、Ore `96CF3B07` 库存补到 60000；`645B10E4` 为二者 3→3 检查 | 不能据它算原料消耗率 |
| 内部加工 | `6001451B` 消耗 `415586B3/D3C17458`，另一规则写回，跨六工厂复现 | 两资源尚未正式定名，不可直接命名 Omega 成品 |
| 配送 | UI 引用 OmegaFreight、卡车、容量与 OwnedBuildings；引擎提供运输与 sink 协议 | 本轮尚未闭合某批成品从工厂到 RCI 的同一事务 |
| 加盟/收入状态 | 本轮静态找到本地状态、ProfitToken 与全局 Income/OmegaIncome 同时变更 | 并未恢复全套加盟门槛、脱盟触发及送达关联 |

本轮新增的收入证据：UI 将 `45996748` 定名为 `kResourceIDIncomeFromOmegaBuildings`，`107FCDCC` 为 `kResourceIDIncome`。

- `41243F57`：本地 `18867D33` 是 500→500 检查，`904BFA65` 与 `7DD2B9AF` 各 0→1；全局 Income、OmegaIncome 和 `2CA33BDB` 各 0→250。
- `4848B150`：本地同类门槛为 100→100，并对第二作用域的 ProfitToken `CF526BAE` 做 0→1；全局同样增加 250。探针将该段命名 nearby，但具体是否连接对象/事务须解码控制标志后才能确定。
- `492739AC`、`C483217B` 等存在全局 OmegaIncome 的 250→0 操作。它们与增加分支构成账本增减证据，但尚未证明各自对应哪一个生命周期事件。
- `508C21AF` 同时从本地 `2D054B75` 动态读取数量，写到全局 Income 和 OmegaIncome 的输入字段；不能把基础值 999999 当成固定扣款。该记录调度参数 rate=15；是否真的周期执行还取决于挂载入口及控制状态。
- `CE820C5B` 对 OmegaIncome 有 0→999999 的基础输出，存在动态来源；不能解释为发九十九万现金。

这支持“局部加盟状态与全局收益账本协同维护”的模型，而不是“每次送到一车就直接加 250 现金”。全局 Income 是统计/结算链中的一个资源，实际财政入账的消费者仍需继续追踪。即便反编译默认 rate=16，也不能断言事件型记录每 16 tick 自动加盟一次。

旧证据详见 `omegaco-factory-deep-dive-20261023.md` 与 `er2-static-three-unit-analysis-20261023.md`。本轮没有新的游戏内采集，不把旧 capture 当作当前版本的运行验收。

## UPS 的可实现设计

先把玩法定义清楚：建议第一版做“RCI 周期产生收件需求，分拣中心向有需求的楼配送”。如果还要求居民寄件、揽收、分拣、再送指定收件人，那是第二条反向物流链，不能与本方案混称。

**核心状态**应分开定义，下面的名字都是设计名，未注册为游戏资源：

| 所属 | 建议 bins/状态 | 用途 |
| --- | --- | --- |
| RCI | MailDemand、MailDelivered、MailWaiting、MailOverdue、MailServiceEnabled | 待收件量、收件计数、等待/逾期和服务资格 |
| 分拣中心 | MailStock、TruckAvailable、TruckInService | 可派发库存及车队守恒 |
| 事务 | MailCargo、ReturnTruckToken | 邮件在途货物与车队归还凭证 |
| 全局 | MailGenerated、MailInTransit、MailDeliveredTotal、MailLostTotal | 可观测统计；不能代替实体收件 |
| R/C/I 各自适配器 | 邮件服务贡献、邮件不满及原生可消费的幸福/经营资源 | 使模拟后果进入该类型既有系统 |

邮件需求是缺口，不是“背包剩余空间”。sink 的容量必须与实际可收数量一致。若把 MailDemand 的剩余空间直接当需求，越不缺邮件的楼反而越吸引车。需核验 `GB/SinkCapacity.c` 的 key bin、amount modifier、单位测试与旗标；停用单位返回零容量。单纯添加 sink 属性不证明运行期已正确登记并刷新。

**规则分工**：

1. `RCI_GenerateDemand` 在启用的服务周期生成需求，容量约束时应明确采用丢弃、积压还是转逾期策略。不要让需求满仓使全楼其他资源生产停摆。
2. `Center_Sort` 在有工作人员、水电、预算/输入和成品空间时产出 MailStock。第一版可以由中心模拟外部邮件输入，但必须明确这个边界；不宣称已实现寄件城市网络。
3. `Center_Dispatch` 同时检查库存、可用车和可达 sink；把库存转入事务，并将一辆车从 available 转入 in-service。只能在成功派发后计在途。
4. Traffic Handler 沿道路把事务送到有有效接收能力的 RCI。美术车模型只是表现，必须另有 Agent/TransportEntry、道路模式、sink 和回程协议。
5. `RCI_Receive` 在绑定事务内验证 cargo 和当前需求，扣事务邮件、扣需求、记送达，然后更新接收能力。若选 AutoDeliver，则必须专门证明自动合并与需求消费不会重复记账；复杂需求协议优先研究显式事务交接。
6. `RCI_Deadline` 周期推进等待；逾期产生独立邮件不满。恢复投递应减少邮件不满，不能把停服前的惩罚永久留在楼里。
7. `Truck_Return` 归还车队凭证；不可达、拆楼、关停、拒收和事务销毁都有且只有一次终止处理。不得简单销毁 Agent 后永远丢一辆车，也不能失败后凭空多还一辆。

仅表达普通资源部分的**设计伪码**如下。它不是可直接编译部署的 ER2，运输 options、事务作用域、旗标及生命周期入口有意留待真实模板核验：

```text
Center_Sort:
    require operational AND workers_present
    consume sorting_input + operating_budget
    produce MailStock subject to capacity

Center_Dispatch:
    require reachable MailReceiver AND available truck
    transfer MailStock -> transaction.MailCargo
    transfer TruckAvailable -> TruckInService

RCI_Receive(transaction):
    require enabled AND MailDemand > 0 AND transaction.MailCargo > 0
    accept min(demand, cargo, receiving_limit)
    reduce demand and cargo by accepted quantity
    record delivery exactly once
    apply bounded type-specific service contribution
    route remaining cargo / truck to defined next destination
```

### “快速”必须选择可证明的时间模型

规则链延时不等于车的行驶时间，距离场代价也不等于实际送达耗时。

- **第一版可研究模型**：每栋 RCI 同时只有一轮未完成收件需求，以本地周期计数分出及时/逾期。它衡量该楼的等待服务时间，不是每封邮件的精确车程。分批送达不能把整批等待时钟反复重置，否则长期欠件也永不逾期。
- **逐批 SLA**：每批有可读取的发出时间/年龄及独立身份，送达时比较当前模拟时间与发出时间。现有资源前缀探针未证明任意事务年龄可供 UnitRule 读取，也未证明普通 Agent 自行运行老化规则。必须先找到原生可复用协议；找不到就需要已有 handler 的明确扩展点或引擎修改，不能虚构 `agent.age` 命令。

准确截止时间可进一步用固定时间窗/轮次分桶研究，但会增加资源、目的地和迟到交接协议。不要直接添加十几个资源后宣称解决。

### 快乐度接入不能用一个字段包办 RCI

住宅原生有 HappinessToken、购物/税率等不满来源；商业经营使用 ProfitToken 等体系，工业也有自己的运营条件。住宅成功购物的快乐甚至先写入消费者事务，再由返家链交回住宅。给所有楼直接写 HappinessDisplay 只会制造显示，不代表模拟改善。

邮件应有独立来源和贡献账，适配器分别调用 R/C/I 真正使用的资源/规则。幸福满仓时不应阻止真实收件：可以让投递先记账，再由独立的饱和奖励规则处理；不满也应有上限、恢复和停服策略。首次启用应有宽限期，不能让全城旧楼立刻产生欠件惩罚。邮件资格关闭后，未结需求及在途件要有明确处置。

## 配套依赖与加载阻塞

必须闭合：新 ResourceEntry → bins → RuleSet → 有效 bundle → 建筑入口；以及 TransportEntry/Agent → 已有 Traffic Handler → 道路接入 → sink 三列绑定 → 接收 UnitRule → 回程和销毁分支。RCI 升级/降级、拆除、停用、重载、各财富密度与受支持组件建筑都影响这条链。

只给分拣中心加 bundle 不会让全城现有 RCI 突然拥有 MailDemand。应逐族接入兼容的新增 bundle 或采用已验证的扩展挂载点，并验证已有实例如何获得新状态。未经实证不能假定只改公共模板即可热补所有存档实例。避免复制替换整组原版行为资源，更不能挪用 Omega 资源/旗标导致两个系统交叉记账。

`cEcoGameScripts::Init` 的加载路径按 gameID/addOnID 请求规则集；新增任意 AEB 文件并不证明会被加载。ER2→AEB 编译、规则注册、ID 冲突与索引容量，以及原版 RCI 扩展注入，是上线前四个独立闸门。新机制不一定需要新路径类型；优先复用已注册道路交通 handler，避免浪费有限索引。但新增 sink/运输资源是否满足全部运行期限制仍需实测。

## 验证顺序与未完成范围

本轮：AEB 完整边界解析成功、27 条筛选成功；现有 `test_school_rule_schedule.py` 4 项通过。它们验证静态解码，不验证 UPS 玩法。新脚本不访问进程或部署包。

下一阶段首先闭合一份注册成功的新规则，随后在新菜单项的测试中心与一个明确接收者之间证明一次实际货物交接，再扩展全城 RCI。每步保留 tick、源/目标身份、rule ID、事务身份、bins 前后值及失败阶段。

验收覆盖：近距离及时、拥堵迟到、断路、缺员、缺水电、库存/幸福满仓、部分配送、多中心并发、接收楼拆除/升级、中心关停/拆除、拒收重派、返家、存档重载和关闭邮件功能。数量守恒、车队守恒、账本登记/撤销与幂等必须分别检查。新增统计必须有真实消费者，UI 同时提供中英文。

任何将来部署均遵守仓库隔离、哈希、台账、新菜单项与渲染冻结规则。游戏冷启动及日夜显示只由用户确认；本轮无部署、无游戏内验收。

**仍未闭合**：Omega 成品及隐藏缓存正式命名、加盟与脱盟完整控制图、具体货物事务到收入状态的因果、收入账本到现金的最终结算、UPS 新规则零售注册和精确逐件 SLA。上述缺口不影响提出设计，但不能据此宣称现有工具已能直接生产可玩的 UPS 成品。
