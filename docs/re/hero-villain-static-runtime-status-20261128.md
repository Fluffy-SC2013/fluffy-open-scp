# 英雄恶棍：静态覆盖总账与运行探针

2026-11-28。任务顺序：先尽可能完成当前语料的静态机制研究，再对已有游戏进程定向观察。没有更换游戏包、改配方或启动游戏。

## 静态覆盖总账

| 层 | 已完成 | 明确边界 |
| --- | --- | --- |
| 文本与宏 | 23份AEC，13宏、66调用；展开331条唯一UnitRule与3条GlobalRule，逐行保留原文/调用栈 | 限定语料预处理器，非全ArgScript实现；8个外部时间符号保留 |
| 名称身份 | 331个UnitRule名在早晚两版AEB全部命中 | 晚版332条中的CF6A7344无源名；不擅命名 |
| 字段对照 | 3,732项：3,730相同，2项技能运输路由跨版本差异；覆盖资源操作、fromBin、第二作用域标记、显式应用次数、成功失败目标与本语料运输数组 | 逐项覆盖见field-comparison.json；不把已覆盖字段一致扩大成全部语义等价 |
| 外部控制流 | 6个外部目标全部在主AEB命中 | 复用原生犯罪、伤病、消防、疏散；未声称这些基础系统全库已穷尽 |
| 有效装配 | 8个具体Unit的父继承、排除、多provider、声明bins/绑定、常态/事件/sink/玩家入口 | 不模拟所有最终PropOp结果，也不以静态表代替城市实例 |
| 潜在可达 | 加入动态注册玩家规则列后，全部HV provider入口与规则边闭包327/332 | 剩5条缺本语料入口；不等于已证明死代码 |
| 医疗状态 | 主库bit25有23条读写规则，3置、2测、18清；与伤者/响应者交接关联 | 正式枚举名仍未知，运行状态与失败可达性待捕获 |
| 运输与生命周期 | 普通/超级车/Reticulator父链，switchTo年龄寿命阶段、返家/逃逸/监禁/机器人链 | mAge各handler准确时间基准、所有场景可达性待实机 |

分报告：

- `hero-villain-unit-rule-lesson-01-20261128.md`：本地、全局、事务和简单行动。
- `hero-villain-unit-rule-lesson-02-bindings-20261128.md`：bundle多provider、sink与实际加载。
- `hero-villain-static-macro-closure-20261128.md`：宏、规则图及逐字段对照。
- `hero-villain-static-transport-lifecycle-20261128.md`：医疗控制位、运输阶段与生命周期。
- `hero-villain-effective-assemblies-20261128.md`：具体建筑装配与玩家入口。

这是当前明确语料的静态收敛，不是整个引擎和语言已完全逆向。未知项留在各报告中，没有借“开始运行探测”把它们标记通过。

## 新探针为什么不继续只看库存

新增 `probes/runtime/hero_villain_capture.py`、`hero_villain_agent.js`、`hero_villain_summarize.py`。

观察点：

1. `CanRunRule`：记录原生允许/拒绝，保留执行前后资格状态；涵盖运输接收预检，不能一律计为调度尝试。
2. `RunRule`：记录本地/全局/绑定事务的选择资源、控制位、应用次数和原生返回值。返回值不等于成功链是否触发；前后净变化也不是每条ApplyBinRule操作的独立证据。
3. `ScheduleTransactionOp`：记录排队的事务操作；与真正执行分开。
4. `DoRedirectTransaction`：直接记录原生调用前后的事务slot/stamp及载荷，建立显式重定向身份边。
5. `DoDestroyTransaction`：保留销毁前身份和释放后的inactive stamp，避免把地址复用拼成旧任务。

规则筛选默认为晚版HV库332个ID；身份、积分、治疗/抓捕/消防预算、犯罪/伤病、开关/模块状态、费用和结果统计使用显式选择资源集合。它不是全城所有规则/所有资源的无界抓取；主库医疗控制位写入不在默认规则筛选内，但实际标志随相关现场快照保留。

事件包含loadedRuleResourceKey，说明实际抽象规则资源来自哪个game/add-on key。**这个key不等于获胜package路径**。若需要最终包来源，仍须用现有provenance观察加载；不能以磁盘最高版本或本轮离线样本冒充实装证明。

## 零售契约校验

只支持本地已验证零售EXE SHA-256：

`2b0aff527baa3aa536aca6c68332c208d1dbd904695f0f985d17d56b128d48ab`

| 项目 | 零售RVA / 偏移 |
| --- | --- |
| CanRunRule | `21F5F0` |
| RunRule | `21DB00` |
| ScheduleTransactionOp | `1DA8C0` |
| DoRedirectTransaction | `1E53E0` |
| DoDestroyTransaction | `1E5280` |
| Unit bound transaction | `Unit+358` |
| Unit stamps vector | `game+584` |
| transaction stamps vector | `game+165C` |
| transaction slots vector / stride | `game+166C` / `C8` |
| transaction资源bins | `transaction+1C` |

这些来自零售PE调用点及函数体对照，未用开发版地址差推算。`retail-probe-contract/` 保存受界定反汇编与哈希。RefFromTransactionSlot检查stamp低位；InvalidateSlotRefs使stamp加2；DoRedirect改变TransportEntry时调用它。所以同一故事任务可跨多个stamp，必须由原生redirect调用桥接，不能单凭同slot拼接。

每个hook在arm前比对真实进程入口24字节；校验全部通过才安装任何Interceptor。脚本同时做vector界限、脚本vtable、Unit位置和Entry、stamp前后稳定性检查。Interception会临时改写入口指令；本工具不称为纯ReadProcessMemory探针。没有spawn分支，不调用游戏函数、不暂停线程、不部署、不备份存档。

## 验证记录

- 宏与字段测试：6项通过。
- Python采集/汇总契约：6项通过。
- JS模拟原生内存/回调契约：5项通过，覆盖拒绝、载荷变化、Unit复用、记录上限、重定向stamp变化和销毁inactive身份。
- 原有调度解码回归：4项通过。
- EXE身份和入口离线预检通过；这是静态预检，不是实机hook验收。
- 具体装配和sink检查另见上述分报告及JSON。

初版JS测试在仓库ESM环境用require导入`.js`失败，改为VM执行真实脚本测试后通过；没有因此绕过测试。后续若更改采集字段或原生offset，需重跑受影响契约测试。

运行入口（由代理连接已有PID，用户不用手动运行命令）：

```powershell
python probes/runtime/hero_villain_capture.py --pid <existing-pid> --seconds 60 --out <new-output-directory>
python probes/runtime/hero_villain_summarize.py <output-directory>
```

首次只做短时接入和身份验证；成功后再做有场景的完整周期。汇总拒绝不稳定Unit身份，单列采集错误、dropped、队列事件和真实原生边界；无事件不解释为无行为。

## 运行期顺序与当前阻塞

1. 用户启动游戏并进入已有城市，先暂停；不改任何包集合。
2. 代理确认PID、EXE身份并安装受控探针，短时验证布局/入口/卸载。
3. 再由用户正常操作触发一次出勤，记录本部费用/身份转移、现场载荷和伤病/犯罪/火灾变化、重定向、返家积分/身份恢复。
4. 逐步覆盖博士访问/手下/技能、超人医疗/抓捕/灭火/攻击、关停/无目标/不可达/监禁逃逸。未配置或未触发的场景保留pending，不主动修改城市凑场景。

准备期间进程清单未发现SimCity；已请求用户手动启动并进入城市。运行期采集尚未执行，不能报告运行通过。只有用户可以启动SimCity，代理不代为冷启动。
