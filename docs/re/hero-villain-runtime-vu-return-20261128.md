# V 博士手下：目标接收与回塔回收的实机证据

2026-11-28。接续首次派遣与超人打击犯罪采集。用户指出“返家”应明确为返回 V 博士大楼；本文统一使用“回塔”。

**后续更正：** 本文首轮固定360秒存在过早截断，不能以缺记录推断无返程。后续改用目标本地状态与在途状态共同结束条件，已实际捕获“派遣→目标内抢劫→创建回程→塔楼回收”的连续实例，见 `hero-villain-runtime-complete-return-20261128.md`。以下原始窗口数字保留，不能当完整批次结算。

## 本轮范围与证据身份

运行中的零售进程 PID12516，EXE SHA-256 为 `2b0aff527baa3aa536aca6c68332c208d1dbd904695f0f985d17d56b128d48ab`。活动 game=`21F41F30`；V 博士 HQ UnitRef=`(344,4)`、UnitEntryID=`AFA6EB12`。采集前再次核对 graphics→game、实例 stamp 与 entry。

用户点击一次“派出邪恶手下”，连续采集360墙钟秒。未启动游戏、未调用游戏行为函数、未修改包集合或存档。Frida 仅挂接已核验零售入口，结束后卸载脚本并 detach。

原始目录：`tmp/hero-villain-live-20261128-12516-vu-return-01/`。

| 项目 | 数量 |
| --- | ---: |
| eligibility | 983 |
| execution | 628 |
| transaction-op-queued | 161 |
| native destroy | 79 |
| native redirect | 19 |
| 合计 | 1870 |
| 丢失、读取错误、身份无效行 | 均0 |

`status.json`保留 EXE、AEB、agent 哈希及卸载状态；`trace.jsonl`为原始记录；`return-report.json`逐条标注源规则名、事务身份、前置载荷及整次调用净变化；`observed-main-static.json`保存本轮执行过的24种主游戏规则的离线资源操作。规则名字来自已核对的源文哈希；未命名主规则保留ID。

## 先纠正“返家”的含义

本轮观察到36次 `VillainBase_AbsorbCriminal`，接收 Unit 均为 V 博士 HQ `(344,4)`。因此这里是回到塔楼，并非迁入普通住宅。

36次中，10次前置 `CriminalXP=0`，26次为1；均携带 `Criminal=1`。这直接证明：**塔楼可以接收没有经验载荷的手下。** 不能把“成功犯罪后才能回塔”作为接收前提；也不能仅凭零经验断言具体为何没有经验，例如未找到目标、被打断或其它失败原因。

这些是接收次数，不是已经证明彼此独立的36个人，更不能把47次派遣与36次接收相减就称为11人被捕。不能按复用的 transaction slot 拼接不同 stamp，也不能把新的回程事务和旧去程事务强行合并。

## 派遣：库存成为运输载荷

tick4703，本部先执行 `VillainBase_SendHenchmen`：local `CriminalHome`14→61、`CriminalsAtLarge`0→47。分类型派遣消耗：纵火2、商店行窃14、抢劫13、抢钱7、谋杀6、逃税3、挪用公款2，共47。

相应 local `DrVuHenchman` 与 `Criminal`从47归零，global `Villain_HenchmenSent`从0增至47。这里47是原生规则的库存/载荷单位，不能不经车辆创建记录核对就称为47辆可见车。

事务头现在显式记录 creator/source UnitRef 和 creationRuleIndex。过滤要求 creator=(344,4)、当前塔楼 stamp/entry 匹配并带正数 Criminal；只匹配 source 不足以确定归属，普通通勤也可能由塔楼产生。原生 redirect 显式保留关联；载荷归零后，已观察身份仍可继续记录 destroy。

## 目标接收：事务载荷变为建筑本地状态

本轮已观察主游戏规则参与，而非只看到DLC规则。

例：tick4766，目标Unit269、去程事务 `(1473,86)`：

| 原始序号 | 规则ID | 整次调用净变化 |
| --- | --- | --- |
| 99 | `984B6375` | agent Criminal1→0、CriminalArsonist1→0；local CriminalArsonist0→1、CriminalLevel0→2 |
| 107 | `C8D5531F` | agent PoliceNeeded1→0、CriminalWealthLevel1→0；local对应值0→1 |
| 111 | `7DC20A2A` | local Criminal0→1；调用后该Unit解除运输绑定 |

商店行窃等其它犯罪类型也观察到相应载荷移交。

因此 UnitRule 行为跨越至少两种存储形态：运输阶段使用事务bin；目标接收后使用建筑local bin。后续定时处理不一定绑定去程事务。不能把“去程事务销毁”解释为手下整个行为已经终止。

**本轮过滤边界：** 目标解除绑定后的本地犯罪处理规则不在creator过滤范围内。这轮尚未把“本地犯罪完成→生成回程载荷”的创建边完整记录下来。24种主规则的执行证据涵盖接收及附带技能运输，不应全部命名为犯罪完成规则。下一次探针需要按已观察的目标UnitRef追踪相关本地规则，并补回程创建关联，不能再依赖bound transaction独自承担全链路关联。

## 回塔：经验奖励与手下库存是两条不同的处理

源文 `tmp/aec-extract/HeroesAndVillains-Scripts_257365692_573AD901.aec` 第325–396行定义接收链，晚版规则身份已经静态核对。

零经验例，事务 `(469,120)`，tick4775：

1. seq273 `AbsorbCriminal`进入接收链。
2. seq275 `RemoveCriminalHome`：本部CriminalHome61→60。
3. seq277 `CheckAgent`：检查agent Criminal，并把global Villain_HenchmenSent47→0。
4. 经验规则eligibility未通过，走onFail到按类型回收。
5. seq280 `...CriminalShoplifter`：agent Criminal/CriminalShoplifter各1→0；本部DrVuHenchman、Criminal、CriminalShoplifter各加1。

第三步清空的是整个global计数，不能用它归零证明所有手下都已返塔。

有经验例，事务 `(160,104)`，tick4819：

1. seq926进入接收，seq928本部CriminalHome51→50。
2. seq932 `AbsorbCriminalXP`：agent CriminalXP1→0，global Temp0→50。
3. seq933奖励Apply的eligibility=false；当前global VillainPoints=6000、capacity=6000，Temp=50。满容量与原文out条件符合此次拒绝，不把单个失败布尔值推广为所有奖励失败的唯一原因。
4. seq935 `ClearTemp`实际applyCount50，Temp50→0。
5. seq937按行窃类型回收：本部DrVuHenchman12→13、Criminal12→13、CriminalShoplifter3→4；对应agent两个身份量归零。

成功获得经验、成功增加点数、成功回收手下并不是一个成功布尔值。当前满点城市能验证经验消耗和奖励失败后的清理/继续回收，但没有验证未满点时实际加50的运行路径。

## 对预编译器和教程的直接要求

- `local`、`agent`、`global`是实际不同的状态空间，不能把同名资源合并。目标接收的“转存local”应能从IR中直接审查。
- 保存onSuccess、onFail及chain的真实边。XP不足走onFail继续回收；兑换失败后的chain继续清Temp，绝不能把链写成遇到失败就整段终止。
- 数量重复应用需要保留：派遣按类型批量应用，清理Temp也实际应用50次。applyCount、maxApplyCount与资源容量必须一起解释。
- 接收入口依赖Unit→bundle→sink→接收规则的完整挂载；规则名字本身不会让任何楼自动接收手下。
- 行为模型同时需要运输阶段、目标本地阶段、回程阶段与接收清理阶段。教程不能只画一条“车辆到达→加点数”的箭头。
- 仿邮件配送的后续设计应分别定义在途邮件、目标待处理/已送达状态、期限、快乐度效果和回收协议；本轮证明了阶段分离的必要性，尚未验证新增资源或新sink在零售版的注册能力。

## 验证与下一缺口

探针JS测试9/9，Python H&V测试13/13，包括creator与source区分、旧stamp拒绝、普通通勤排除、载荷消费后仍观察销毁、解除绑定不虚构为cargo归零。实机1870行无丢失/错误/无效身份。

仍需补：目标本地犯罪完成规则、回程事务创建与去程关联、未满点奖励成功、不同犯罪失败与被捕后的恢复。没有将静态检查或探针无错误标为这些业务路径全部通过。
