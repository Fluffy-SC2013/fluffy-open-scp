# 英雄恶棍具体资产装配与入口覆盖

2026-11-28。语料是本轮重新导出的主模拟包287520926、H&V模拟包277156632和DLC0。所有来源与完整属性在同目录已有dump；不以最高磁盘版本代替实际加载版本证明。

## 具体资产与依赖

新增只读脚本 `probes/runtime/hero_villain_assembly_audit.py`，输出 `tmp/hero-villain-language-20261128/assemblies.json`。对以下8个具体Unit，逐字段保留父继承来源、有效四级bundle列、排除、每个ID的全部主包/HV provider、bins/容量/初值声明、参数绑定列、常态/事件/sink/玩家规则入口。

| 对象 | Unit | bundle请求数 | 有效provider数，不含core | 入口行数（保留重复） |
| --- | --- | ---: | ---: | ---: |
| 超人总部 | `41EFC000:F9CF2544` | 40 | 36 | 174 |
| 超人车库 | `41EFC000:EEE2131C` | 22 | 22 | 112 |
| Reticulator | `41EFC000:72DEA62B` | 22 | 22 | 112 |
| V博士总部 | `41EFC000:AFA6EB12` | 49 | 45 | 378 |
| V博士车库 | `41EFC000:BB488695` | 22 | 22 | 111 |
| V博士实验室 | `41EFC000:8741CA5F` | 22 | 22 | 111 |
| 高科技机械厂 | `40E0C000:6B809EF1` | 54 | 59 | 324 |
| 具体住宅 | `40E0C000:10DAF7BF` | 54 | 58 | 312 |

8个对象在此显式语料内均没有缺失父属性或未解析的有效bundle请求。provider数量可大于ID请求数，正是DLC跨组同ID累加。入口行数包括其它已有基础行为，不能当作英雄规则数量。

JSON保留全部bin表和绑定依赖，但**不模拟最终bin容量、动态PropOp或运行期值**。字段继承采用最靠近子项的声明，bundle请求仅使用继承后有效列；没有把同一继承列从每层再累加一次。最终执行还受分组加载、表格origin/type检查与运行状态控制。

## 本部和模块的实际入口

| provider | 常态入口 | 关键事件入口 | 返回sink对应规则 |
| --- | --- | --- | --- |
| HeroBase `2EC2F2F2` | ProcessPrison `2339B791`、ProcessEscape `28224A31`、SandboxFill `7732140C` | `08327D49`含Switch_On `E0701A77`、SetMaxisMan `0B4137BD`；`08327D4D`含Switch_Off `CF79B58B` | `534D2AE1` |
| HeroGarage `3F4FFDFA` | SetCost `53518894`、Switch `0354EE41`、SandboxFill | `08327D4D`含Switch_Off `9F996073` | `396D08A9` |
| HeroReticulator `570CB3C5` | SetCost、Switch `117B4044`、SandboxFill | `08327D4D`含Switch_Off `ABF3CDDA` | `8669AC18` |
| VillainBase `573AD901` | ConvertToHenchmen `BB80D0AE`、DrVu_Patrol `A2916FC2`、两档CreateSkill、ProcessEscape `6082EC3E`、SandboxFill | `08327D49`含SetDrVu `CC2A60ED`、OnCreate `F5824D87`；`08327D4D`含Switch_Off `73C69B76` | AbsorbCriminal `812FDEAC`四个sink、DrVuReturn `22AD259F`、FightMaxisMan `1A65F588` |
| VillainGarage `3EF3DF2D` | Switch `1830164C`、DrVu_Patrol `E5DAE67E`、SandboxFill | `08327D48`含建造扣分`0D7D0AB0`；`08327D49`含CheckRelocks `DB28CDE9`；拆除含Switch_Off `F69472A2` | `1A7BD5B3` |
| VillainLab `A3369E07` | Switch `BAA59D92`、SandboxFill | 建造扣分`CD9C1542`、CheckRelocks、Switch_Off `04B8FF38` | `B729B3C8` = HeroBase_Placeholder |

表仅摘核心ID；所有通用创建、销毁、健康、消防、劳工及玩家字段在JSON中。未凭事件slot序号给未知slot编造事件名称。

实验室sink挂HeroBase_Placeholder不是笔误整理：原始provider确实如此。分析器必须显示真实引用和其来源，不能按文件名角色替换。

## 玩家动作入口是第四类调用源

如果只统计常态、固定事件槽、sink，H&V晚版332条UnitRule只能从provider入口和success/fail闭合302条，容易把派遣、机器人释放、开关等误报未挂载。

`GB/PlayerRulesFromScripts.c` (`0x6171D0`) 从主模拟属性及每个add-on模拟属性的 `0C613085` 读取**字段ID列表**；`GB/cEcoUnitEntry/FillFromProps.c`把列表传入AddBundle，AddBundle再按这些字段ID读取bundle里的规则数组。H&V增加 `0E6996B3/B4/B5/B6` 四个玩家动作字段；基础列表另有 `0C614160` 开关等。

因此这些规则不是源码中缺失rate、也不是入口未挂载：它们有不同的玩家动作入口。脚本从实际注册列表取列，未硬编码只扫描四个H&V字段。

加上注册玩家入口后，全部H&V providers共327/332条UnitRule可从常态/事件/sink/玩家入口及success/fail得到静态闭包。仍有5条：

```text
28693BEA
4EBA133D  HeroVillain_VillainLeave_TriggerEscaped
7B354B4A
CF31F9FF
D4F56539
```

这5条只能称“无本轮provider与规则边入口”，不能直接叫死代码：本轮闭包不包含所有global规则动作、Unit core、外部handler直接调用或自定义事件。已知恶棍返家失败写到HeroLeave_TriggerEscaped，与单独的VillainLeave_TriggerEscaped没有入边相互印证，但未证明此路径游戏内可达。

## 对探针和静态分析器的影响

- 生命周期与派遣观察应保留入口类别及属性来源；只hook常态调度会漏玩家动作和sink接收。
- 模块的local/connected交接只有在实际effective provider组合存在时才有意义，不能只看源文。
- bin列、参数绑定列必须与声明provider一起保留；本轮未算最终运行数值，不能凭“无missing bundle”报告行为完整运行。
- 327条是潜在可达闭包，不是一次游戏会话必须执行327条。失败分支、sandbox、机器人、模块组合会互斥。

复跑：

```powershell
python probes/runtime/hero_villain_assembly_audit.py --dump tmp/hero-villain-language-20261128/main-properties.txt --dump tmp/hero-villain-language-20261128/hv-properties.txt --dump tmp/hero-villain-language-20261128/dlc0-properties.txt --binary tmp/rosetta/hv_277156632.aeb --out tmp/hero-villain-language-20261128/assemblies.json
```
