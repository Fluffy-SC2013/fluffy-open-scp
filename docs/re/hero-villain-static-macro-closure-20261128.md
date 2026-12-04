# 英雄恶棍：宏展开、规则图与静态覆盖边界

2026-11-28。限定早期 `HeroesAndVillains-Scripts_257365692` 的 23 份原始 AEC，两个入口 `8F06F716`、`F6ED959D`。仅静态分析，未访问游戏进程。

## 已闭合的文本覆盖

新增 `probes/runtime/hero_villain_expand.py` 是**限定本语料的预处理探针**，不是通用 ArgScript 编译器。它顺序处理 include、set、define/create、if/elseif/else/endif；保留每行的原文件、行号及宏调用位置/参数。`expanded.json` 可以从任何生成的规则行返回作者原文。

结果位于 `tmp/hero-villain-language-20261128/expanded/`：

- `expanded.er2`：去掉宏和解析期条件后的文本，含显式保留的外部时间变量。
- `expanded.json`：逐行来源和宏调用栈。
- `rules.json`：331 条唯一 UnitRule、3 条 GlobalRule、控制流边、外部依赖与两版本身份对齐。
- `external-main-rules.json`：6 个外部规则目标在主游戏 AEB 中全部命中。
- `unnamed-rule.json`：DLC AEB 中唯一未由源文恢复名字的 UnitRule。

331/331 个 UnitRule 名字哈希在早期 4/2/13 与后期 5/2/14 AEB 中均命中。早期只验证 Unit 段身份，不称完整解码；后期资源前缀探针完整验证外层结构。跨版本哈希命中仅证明身份存在，不能证明参数或全部行为不变。

晚期 AEB 共有 332 条 UnitRule，未由原文命名的一条是第 0 条 `CF6A7344`。它的可解码资源前缀为 global `8A65F150` 1→1，无其它四范围操作及 fromBin；这个 ID 也是 H&V add-on 的模拟属性身份，但本轮不能据此恢复它的正式名字或断言其为编译器生成守卫。

## match 的真实语义，以及旧探针的问题

开发版 `anonymous/cMatchFunction/EvalInt.c` (`0x8FA570`) 实际调用 `EA::StdC::WildcardMatch(str1,str2,false)`：第二参数是通配模式，匹配不区分大小写。旧 `tmp/rosetta/aec_parse.py` 使用 Python 字面相等，且没有可靠支持 `not match`、多个 match 的 `or` 和全部嵌套条件。

本次探针对真实语料使用到的语法采用明确的布尔表达式树，仅允许 match、not、and、or 和括号；未知表达式拒绝。通配支持 `*`/`?`，对未核验的 `[]` 模式拒绝，不宣称 Python fnmatch 与 EA 所有通配边界完全等价。

旧展开产物多生成了 8 条不应出现的规则：HeroBase/HeroGarage/HeroReticulator 的 Destroy_CheckUnlock 与 Destroy_Relock，以及 VillainBase 的同两条。原文明确只对 Villain 且非 Base 生成这组重锁逻辑。预编译器若错误保留这些分支，输出仍可能看似语法有效，但行为已改变。

## 已恢复的主要宏族

### 建造与拆除

HeroVillain_CreateDestroy 将 Hero 的 Base/Garage/Reticulator 及 Villain 的 Base/Garage/Lab 展开成创建/拆除/沙盒销毁规则。只有 Villain Garage/Lab 的普通拆除继续按当前积分检查解锁并可能重锁。`${Villain&{building}_VillainPointsNeeded}` 必须先替换参数形成变量名，再解析常量；不能把变量匹配当成一个没有嵌套替换的正则操作。

### V 博士手下生成与派出

常态入口 `VillainBase_ConvertToHenchmen` 每 61 tick 尝试：营业/活跃、博士未被监禁，清 Temp；之后增加 Crime 地图、按本地 Criminal/CriminalHome 统计，再读取现有概率旗标选择四种犯罪类。不是在 if 处独立掷骰。

生成宏为低/高犯罪类型各生成规则，更新本地 Criminal、DrVuHenchman、具体类型和全局 CriminalsAtLarge 等账本；随后比较 Temp 与本地 DrVuHenchman_Max，尝试占用离家空位，或立即派出超额手下。Vandal 的 low/high 参数都为 CriminalArsonist，这是原文事实，不能擅改为另一个类型。

派遣宏按照八种犯罪类型串接；部分严重罪犯创建专属车，其余使用财富档通用 CriminalCar。PoliceNeeded 对 Murderer 输出 2，其余输出 1。白领类型选择 CriminalWhiteCollarTarget，其余选择具体犯罪目标，并配置返家、备用返家、离城路径。`-perApplication` 与 maxApplyCount 共同决定多次应用对应创建事务的方式，精确运行语义仍须配合执行器和运输代码。

手下返家先处理 CriminalHome、有效罪犯和 CriminalXP；经验按 `VillainPoints_PerCrime=50` 经 Temp 转成 VillainPoints，之后按具体犯罪类型回收本地库存、检查 3000/6000 的车库和实验室解锁。每段的容量失败、chain 清理与重新派遣属于真实控制流，不能用一条“犯罪成功就加 50”替代。

### 超人任务和现场处置

车库任务宏生成 NeedsAmbulance 与 CrimeInProgress 两套派遣/扣费/标记规则。医疗车装 HealthOutreach=12；抓捕车装 PoliceOutreach=8；它们不应因 if/elseif 展开错误同时携带两种预算。

Reticulator 宏区分 ActiveFire 与 Disaster。前者装 FireRetardant=5；后者要求全局 HeroPoints 至少 5000，并设置 MaxisMan_Attacking，目标包括机器人和恶棍本部。这里是门槛，不等于这一行消费 5000 分。

犯罪抓捕宏依次测试八类罪犯，更新目标楼、事务、全局和区域账本，停止对应演出，按剩余 PoliceOutreach 继续找案件或去监狱。医疗宏生成住宅/工作 × 三财富档的恢复与失败送出市民规则。返回宏则生成六种带清理后继及一个普通返回规则，其中条件可以决定规则声明行本身，不能先用简单块配对解析未展开文本。

### 教育技能

V 博士技能宏分别生成 E2/E3：按小时触发创建 SkillToken，输出基础 300、按手下数量追加 8，再测试实验室并按事务现有数量追加，最后经 pipe 发向对应 SkillConsumer。它与博士本人驾驶访问工厂是两条不同机制，不应因为都提升工厂表现而混成一条路径。

## 明确的外部依赖

控制流六个外部目标全部在主 AEB 中找到：

1. CriminalTarget_PoliceArrestCriminal_ClearCriminalResources
2. CriminalTarget_ReturnRegionalCar
3. CriminalTarget_TurnOffCrimeAlert
4. Evacuation_BeginDisasterEvacuation
5. Flammable_CleanupFire
6. Injury_CheckForPlague

这表明 H&V 复用了原生犯罪、疏散、消防清理和伤病系统。匹配到定义不等于已分析这六个系统的全部传递依赖，更不等于运行期已经走过。

八个外部时间变量仍原样保留：GameHour、ThirtyGameMinutes、GameDay、Hour19、Hour7、Hour8、SixGameHours、TenGameMinutes。它们属于主环境依赖；本探针不凭常识填时间单位或值。

## 回归与下一步使用方式

`test_hero_villain_expand.py` 三项测试通过：引擎 match 对应的大小写/通配和布尔表达式、带 # 的字符串注释边界，以及实际语料的专属车/警力预算、医疗与警务分支互斥、条件生成规则、嵌套变量名和来源记录。

本产物可作为“语料预展开器”的起点，而非完成的语法分析器。现阶段不支持通用 namespace、redefine、任意表达式函数、块注释或全部引号转义语义；真实输入超出已识别范围时不应使用它编译包。还需将宏展开后的每条资源操作/控制位/运输字段逐项与 AEB 对照，再建立有效 bundle 和运行状态下的完整调用图。

## 追加：逐字段对照，不能止于名字命中

新增 `hero_villain_field_compare.py` 对上述 331 条展开规则逐项比较晚版 AEB。最终结果 `expanded/field-comparison.json`：**3,732 项字段检查，3,730 相同，2 项运输字段差异**，覆盖如下。

| 字段类 | 检查数 | 范围 |
| --- | ---: | --- |
| resource | 1760 | 四个物理资源段的键集合与可定值 input/output |
| fromBinOps | 331 | 动态数量来源作用域、来源资源、剩余容量位、目标资源与写模式 |
| minApply / maxApply | 257＋257 | 源文显式声明的最终值，含无参 maxApplyCount |
| successRule / failRule | 331＋331 | onSuccess/onFail 及 chain 双边目标，含显式无目标 |
| secondScope | 134 | agent/connected/nearby 对应的事务/连接标记位 |
| transport | 331 | 目的地 ID 与顺序、普通 sendTo/or/resendTo 的原始时间 -1、switchTo 的原始两时间值、dieAfter 的终止操作；包含空数组检查 |

资源语法本语料没有 unsupported 项；支持数值 in/out/is/atLeast/atMost，以及动态 `Resource@scope`/`!Resource@scope`。例如 is N 映射 input=N、output=−1−N；动态模式比较 fromBin 的字段，而非把预置哨兵 999999 当成真实数量。第二物理资源段与逻辑 agent/connected 区分，也在比较中显式保留。

最初出现的两项差异来自比较器错误地立即验证前一条 `applyCount 1`。真实 `HeroEmergencyResponse_Crime_DepositAtFullJail` 紧接着写无参 maxApplyCount，最终 AEB min/max 都为 0/0。按声明顺序计算最终值后差异消失。这是命令覆盖行为的真实样本，不应误报为跨版本缺陷。

初轮将 6 条使用 dieAfter 或无目标 resend 的规则标为 unsupported；进一步读取 `GB/GetNextDestinations.c` 与 `GB/cEcoGame/DoRedirectTransaction.c` 后完成有限对照：RobotKills 的 dieAfter 0.5 对应末项 `(0,0.5,0.5)`，消费端 op0 调用 DestroyTransaction。裸 resend 的三个 RobotTarget 规则运输数组为空、flags=0x01000000，并非插入 op1（RevertTransaction）；DoRedirectTransaction 在无新运输操作/运输类型/handler 变化时直接保留旧路由。不能把裸 resend、特殊 op1 和普通 resendTo 混为一谈。

最终暴露的两个真实源文/后期编译数据差异是 `VillainBase_SendSkill_E2/E3`：早期源文均为 sendTo SkillConsumerEx，加 dieAfter 40；晚期 AEB 各有三个目的段（时间分别为 -1、30、30），最后 op0 的时间为 90。这两条必须明确作为跨版本对照差异保留，不能把早期源码当作后期实时路由的完整说明。输入文件版本不同，尚未逐字段解码早期 AEB 来确认变更发生于何补丁。

数组逐项为 `(ID,minTime,maxTime)`：

| 规则 | 早期源码推导 | 后期 AEB 实际 |
| --- | --- | --- |
| SendSkill_E2 | `(59ADE1B5,-1,-1),(0,40,40)` | `(698E3198,-1,-1),(59ADE1B5,30,30),(44A0D454,30,30),(0,90,90)` |
| SendSkill_E3 | `(59ADE1B4,-1,-1),(0,40,40)` | `(580E5E0F,-1,-1),(59ADE1B4,30,30),(C9DCE9F1,30,30),(0,90,90)` |

本语料资源操作和已研究运输编码无 unsupported 项，不表示支持全部 ArgScript 语法。repeatAfter 等未在此来源中验证的指令仍应拒绝/保留。即便目的地及两个时间字段相同，也不能单靠字段对拍声称整个 handler 倒计时语义已完全恢复。

追加 `test_hero_villain_field_compare.py` 后，两份新增测试文件共 6 项通过，覆盖条件负输出编码、动态模式与 !、未知数量显式记录以及实际 331 规则的字段比较；实际语料测试明确要求保留上述两项技能路由差异，防止分析器通过忽略差异伪造一致性。没有把控制位掩码、调度外部时间常量、事件/图形、PropOp 特化和完整 handler 动作列入已验证范围。

```powershell
python probes/runtime/hero_villain_field_compare.py --rules tmp/hero-villain-language-20261128/expanded/rules.json --binary tmp/rosetta/hv_277156632.aeb --out tmp/hero-villain-language-20261128/expanded/field-comparison.json
python -m unittest discover -s probes/runtime -p 'test_hero_villain_*.py'
```

复跑：

```powershell
python probes/runtime/hero_villain_expand.py --source-dir tmp/aec-extract --binary tmp/rosetta/hv_277156632.aeb --early-binary tmp/rosetta/hv_257365692.aeb --out tmp/hero-villain-language-20261128/expanded
python -m unittest discover -s probes/runtime -p test_hero_villain_expand.py
```
