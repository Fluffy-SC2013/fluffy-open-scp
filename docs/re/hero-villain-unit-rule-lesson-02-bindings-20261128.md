# UnitRule 第二课：DLC 如何接入原有建筑，以及车辆怎样调用现场规则

2026-11-28。接续第一课，范围为 V 博士访问高科技工厂、Maxis 超人医疗接收、HQ 与普通车辆挂载。只读原版包、已有源码与反编译，没有启动游戏或修改包。

## 1. 最关键的新发现：bundle ID 对应多份 provider

基础高科技模板本来就引用 bundle `639A8B27`；英雄恶棍 DLC 没有在每栋工厂旁重写一套 Unit。它在自己的 bundle 组里增加了同 instance 的属性文件：

| TGI | 内容 |
| --- | --- |
| `00B1B104:40E0C700:639A8B27` | 基础工业资源、常态规则与创建/移除事件等 |
| `00B1B104:41EFC700:639A8B27` | DrVu_HighTechTarget bin、早晚资格规则、访问 sink 与接收规则 |

这两份不同 TGI 的资源是并存扩展，不能按 instance 把后者当成前者的替代品。

引擎证据：

1. 主模拟属性 `40800200:622B9CD7` 的 `0A30A559` 注册 `40E0C700`；H&V 模拟属性 `40800201:8A65F150` 同列注册 `41EFC700`。`0A30A557/558` 分别注册各自的 sink/transport 组。
2. `GB/cEcoGameScripts/AddBundlesFromGroupIDs.c` 枚举注册组，把每份 bundle 以 instance 为键加入 mBundles，没有在此以 ID 消除其它组的同名项。
3. `GB/cEcoGameScripts/BundlesForID.c` (`0x61CAB0`) 使用 equal_range，返回 ID 相同的一段 provider。
4. `GB/cEcoUnitEntry/FillFromProps.c:352–389` 对未被排除的 bundle ID 调 `BundlesForID(id,64,...)`，循环对每份结果执行 AddBundle。这里的 64 是这处调用的返回缓冲上限，不应推广成所有引擎对象的统一上限。

因此链接关系应是 `bundleID -> provider[]`，每份 provider 保留完整 TGI 与包来源。普通 Property 的父继承、同 TGI 的包覆盖、跨组同 ID bundle 累加，是三种不同机制。它们的数组覆盖、顺序与冲突规则不能混成通用字典合并。

本轮对 `639A8B27`、`CC2A40B4/B5/B6`、`234B6693` 均确认基础组与 DLC 组两份 provider。没有据此声称任何 add-on 任意同 ID 都合法，也没有证明第三方新 add-on 的注册路径已经可用。

## 2. V 博士工厂访问的实际入口

基础模板 `00B1B104:48E0C000:A609EF17` 的 `0A0209A3` 包含 `639A8B27`。其父链为：

```text
A609EF17 → 1FE7D7A1 → 5729300E → 9EC474FF → 593B61D2
```

本轮闭合到这条模板链；没有声称已逐个遍历所有具体建筑变体、排除项和现有城市实例。

DLC provider `41EFC700:639A8B27` 配置：

| 字段 | 值与意义 |
| --- | --- |
| `07E0AD23/24/08635E12` | DrVu_HighTechTarget `DACC2A94`，容量 1，初值 0 |
| `08080D58` | `41C6D61A` / `5D0D6E95`，对应清除/设置访问资格的常态规则 |
| `0A2725CE` | sink `DACC2A94` |
| `0A2725CF` | 接收规则 `3FB7CBED` = DrVu_ArriveAtHighTech |

这里“资格资源”和“目的地类别”恰好使用同一 ID，但分属 resource 与 sink 两个表；分析器应保留类型，不能只存一个全局 ID→对象字典。

sink 本体 `41EFC500:DACC2A94`：

- `0A810F28` 指向资格资源 `DACC2A94`。
- `0B555629=true`。在 `GB/SinkCapacity.c` 里 mResourceInvert=true 返回 amount，false 才返回 capacity−amount。因此这里资格=1 时吸引一次访问，资格=0 时不再吸引。
- `0A810F29=[20,28,14]`、`0A810F2A=[false,false,true]` 是控制位测试。保留位号及值，不在缺少枚举证据时给每一位猜名称。
- `0C7CB094` 包含 `54ABDF8C`，名称哈希对应 CarTraffic。

到达规则消费本地资格 1，同时只测试事务的 DrVu，并转入第一课的 ProfitToken 奖励与 resend。资格消费后 sink 容量会随更新变为 0。这解释了为何日间可访问资格应由现场维护，而不是只让派出车辆无限重复奖励同一工厂。

晚间是否一定阻止已经在途车辆进入、争抢同一个目标的精确行为，还取决于最终 CanDeliverTransaction 检查及 handler 调度。本轮不能以容量设计代替实际多车时序验证。

## 3. 超人医疗接收：复用既有医疗 provider

住宅模板 `48E0C000:2C506C96` 的 `0A0209A3` 引用 `CC2A40B4`；另外两个住宅医疗 ID 为 `CC2A40B5/B6`。对应三个 DLC provider 均追加同一个超人医疗 sink，但指定住宅治疗规则。

工作场所共用医疗 bundle ID `234B6693`。本轮在多个基础模板中找到其引用，例如 `48E0C000:1FE7D7A1`；不同建筑层级的引用列有 A2/A5 等区别，应按继承结果处理。

| provider | 新增 sink | 对应接收规则 |
| --- | --- | --- |
| `41EFC700:CC2A40B4/B5/B6` | `3E0BB037` = NeedsAmbulance_MaxisMan | `913B5BE0` = HeroEmergencyResponse_NeedsAmbulance_Residential |
| `41EFC700:234B6693` | 同上 | `51AC1DFD` = HeroEmergencyResponse_NeedsAmbulance_Work |

接收规则由第一课所列 AEC 的宏展开生成；本轮通过原文参数、FNV-1 名字和已配置 sink 引用核对身份，没有把旧宏探针当完整编译器。

基础 `40E0C700:CC2A40B4` / `234B6693` 提供 Ambulance、Injury、伤者财富分档等原有资源与医疗入口；DLC provider 的 bin 列为空，增加的是超人接收协议。若构建器只带走 DLC provider，会失去治疗规则实际依赖的伤病和容量资源；若只取基础 provider，则没有超人接收入口。

医疗 sink `41EFC500:3E0BB037` 的 key resource 是 **Ambulance `E3101F25`**，并非 Injury。它还有控制位测试 `[25]`；值列缺省的处理由 FillFromProps 解释。由此应将“接收能力”“有无伤者”“行动载荷”分开核验，不能简单把 sink 宣传容量当成伤者数量。

本轮未完全恢复控制位 25 的生成与清除链，也未对所有医院、住宅/工作组合做最终有效 bin 与 sink 参数计算。这是医疗接收条件的明确剩余缺口。

## 4. HQ 菜单与本部入口补齐

从 DLC0 包重新读取：

```text
Menu 00B1B104:41F0C900:C7B1BFC6
  menuUnit 0975695F → F9CF2544
Unit 00B1B104:41EFC000:F9CF2544
  父属性 → 48E0C000:2A25CF66
  0A0209A5 → 2EC2F2F2 等五个 bundle
HeroBase bundle 41EFC700:2EC2F2F2
  sink F4DF4A46 → rule 534D2AE1 (HeroBase_MaxisManReturn)
```

Unit 父链继续为 `2A25CF66 → F98BCB35 → 9EC474FF → 593B61D2`，显式语料内无缺项。排除表也保留在证据 JSON 中；不是把父链全部 bundle 无条件视为有效。

这补上了第一课的 HQ 菜单缺口。玩家可见菜单、模拟 Unit、返回 sink 和返回规则各有身份，不能把它们都称作“超人建筑 ID”。

## 5. 普通车 TransportEntry 闭合

| 角色 | 模拟 TransportEntry 与父链 | 最终 handler |
| --- | --- | --- |
| 超人普通车 | `41EFC600:D73BA0EC → 48E0C600:905D2917` | `0A31A734=54ABDF8C`，CarTraffic |
| V 博士普通车 | `41EFC600:40E257E5 → 40E0C600:66B91BDF → 48E0C600:03AD5796 → 48E0C600:305DC2AC` | 同上 |

模拟 TransportEntry 声明可携带的 bins 与容量；派遣 UnitRule 再为本次事务写入具体数量。没有相应载荷槽，只看到 `agent Resource out N` 并不足以认定能成功执行。

DLC0 另有 `41F0C600` 的非模拟镜像，涉及外观、灯光和其它车辆表现字段。不要因为 instance 相同，把非模拟镜像当作脚本创建时消费的模拟记录；完整车辆还涉及其资源与路径过滤，不能仅靠 handler ID 宣称可实际抵达任何道路。

本轮普通车模拟父链、现场 sink 和返回 sink 均有静态记录可追。超级车、Reticulator/直升机及灾害路径尚未在本轮逐个闭合。

## 6. 引擎在到达时怎样执行目标规则

`GB/cEcoGame/CanDeliverTransaction.c` (`0x5F8C80`) 展示了容量发布之外的接收判定：取得接收 sink 的 rule state；对非 AutoDeliver 事务，临时把 transactionSlot 绑定到目标 Unit，再调 CanRunRule，随后清除临时绑定。规则不满足时可以拒绝送达。

`GB/cEcoGame/DeliverTransaction.c` (`0x602E10`) 则在真正交付时绑定事务、执行目标 UnitRule、清理剩余绑定并更新 sink 容量。AutoDeliver 有单独的货物合并和销毁路径；不能把两种协议混成“所有 agent bins 自动加到目标楼”。本轮不额外宣称完整重现了普通车的所有 AutoDeliver 缺省来源。

因此接收阶段：

- `local` 是被访问的工厂、伤者所在楼或返家的本部。
- `agent` 是当前绑定的事务载荷。
- 同一个 `local` 关键字随“谁在执行规则”变化，并不永远指派出车辆的建筑。
- `-resendTo` 由当前现场规则把事务交回运输流程；这也解释了现场能治疗多次、再去其它目标、最终返家的组合。

这些是静态调用关系。尚无本轮同一事务在真实游戏中的完整追踪，不能把它写成已观测到送达。

## 7. 对 OpenSCP 分析器的具体要求

1. 名称解析至少区分 Rule、Resource、Sink、Transport、Handler、Unit、Menu；相同 hash 在不同表里可合法出现。
2. 链接环境需要模拟属性注册组及包身份；bundle 采用 ID→多个 provider，不能按组硬编码只查基础包，也不能把同 ID 一律报重复定义。
3. Unit 有效属性先处理父继承，再解析四级 bundle ID 与排除表，逐 provider 处理 bins、规则、sink 与参数绑定。记录来源与处理顺序；不会由本轮探针自动解决所有合并冲突。
4. 对每条创建/派遣边，校验 TransportEntry 及其继承后的载荷槽、handler 与目标 sink 是否可解析；目的地类别是外部符号依赖，不能当作 Unit 实例引用。
5. 现场规则的 scope 解析需要隐式 transaction 上下文；单看 resourcePrefix.nearby 命名会误导。
6. 校验“发布接收能力”和“实际允许收件”两层契约。静态完整性、可达性与实际成功必须分别报告。

## 8. 证据、复跑与限制

新增 `probes/runtime/hero_villain_binding_audit.py` 消费现有 `package_dump_all` 输出，保留 provider、引用、父链、字段与 dump 哈希。它不是游戏全量装载器，不模拟所有包优先级或运行状态。

本轮现有探针编译成功；读取三份原版包并重新计算 SHA-256：

- DLC0：`7bae9222763752a6cbd8a9c240eb72cf8bc17c2cc86821ca60cb6759c0ef36a1`。
- 主模拟包 287520926：`77ddced4a23a818673e44c19649732390d8771bc5a1434583032e5841baedd04`。
- H&V 277156632：`543974c588ac8860e927d4b7034188a4fba8365c222cccf898de344fb4432e2d`。

`tmp/hero-villain-language-20261128/bindings.json` 的 11 项静态接线检查全通过，五条选择的父链均无缺项。`attachment-references.txt`、`provider-references.txt` 保留现有反向引用探针输出；三个 `*-properties.txt` 保留重新导出的原始属性。

复跑绑定审计：

```powershell
python probes/runtime/hero_villain_binding_audit.py --dump tmp/hero-villain-language-20261128/main-properties.txt --dump tmp/hero-villain-language-20261128/hv-properties.txt --dump tmp/hero-villain-language-20261128/dlc0-properties.txt --out tmp/hero-villain-language-20261128/bindings.json
```

本轮完成模板级、HQ 和普通车静态接线；剩余医疗控制位链、具体建筑最终有效装配、全部车辆模式和宏展开语义待继续。没有部署、没有游戏内路由/行动/渲染验收。
