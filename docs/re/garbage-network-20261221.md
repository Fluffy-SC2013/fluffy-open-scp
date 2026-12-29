# 从原版垃圾系统提取可组合的行为 · 2026-12-21

## 样本与复跑

只读 DBPF、Property、ERZ。没有启动游戏、使用运行时数据、写包或修改 DLL。以下命令在仓库根目录 PowerShell 执行。

~~~powershell
$env:TEMP=$env:TMP=(New-Item -ItemType Directory -Force tmp/fedcx-20261221).FullName
python -B probes/runtime/garbage_network.py --game-root 'D:/ea-games/simcity_offline/SimCity：Cites of Tomorrow' --out tmp/fedcx-20261221/graph.json
python -B probes/runtime/verify_garbage_network.py tmp/fedcx-20261221/graph.json
~~~

沿用 RetailBehaviorStore 的各前缀最高 Scripts 版本、SimCity_Game 和 SimCityDataEP1 离线合并视图。主库 SimCity-Scripts_287520926.package 内 08068AEB:40800200:622B9CD7 解码 payload SHA-256 为 a388e3c15080a4721e7d0047da180f6ee9f38292060c67892fa34b952564c381，共 28,441 条 UnitRule。所选 104 条均来自 SimCity。不能由此推出运行时加载顺序。

证据分层：symbols 为小写 FNV-1 候选名命中及所在组，不能唯一反推原拼写。modules 为选定的 9 个基础组组件、有效字段、入口和沿成功/失败后继可达的规则。rules 保留原始字、资源操作、动态参数、状态位、调度及运输序列。receivers 为基础组组件声明，不保证已有实例可达。externalRuleRefs 在合并视图中反查切片外的资源引用。脚本以已知组件为种子，未自动发现所有扩展包变体。IDs 均为十六进制，区分组与类型。

## 找到的是一组协作组件

GarbageProducer 命中 40E0C700 和 40E0C500，以及非模拟 40E1C500。GarbageConsumer 得到 ED91E3C6，在所读 Property 记录中无同 ID 项。开发者所说的消费端可按职责定位到下列多个组件；不能把其中一个硬命名为 GarbageConsumer。

| 角色 | Bundle（40E0C700） | 静态依据 |
|---|---|---|
| GarbageProducer | D7C62954 | 9 个本地槽，3 对 Sink/接收规则，生命周期和额外回调列。自身无周期入口 |
| 住宅、商业、工业生产 | 0059FA5C、268C8712、54AB8B16 | 分别绑定 GarbageProducer_R/C/I（E1A138AB、E1A138BA、E1A138B0），共同进入 B53B3AB6 |
| GarbageTruckGarage | 863E2B94 | Unit 1EF3B551，车辆库存、派车、回库 |
| 卸货与分流 | C2A99083 | Unit 5244A0A5，同 ID Sink 读取 DBF36F25，接收规则 E4172C1C |
| GarbageDump | 58A15110 | Unit D7B3D048，持有 Garbage。容量由 0BF5C730 × 10 绑定 |
| GarbageIncinerator | 62E0088E | Unit D15F4036，从相连单元取 GarbageToBurn |
| GarbageGlobals | 903FFD26 | 0A8DF590..592 共 50 行，含回收。0A989AFA 指向 20386978、BE0D398F 两条 GlobalRule，均命中主库 |

基础组 40E0C000 按父链逐列覆盖、四列并集减排除得到 198 个生产端候选，R/C/I 分别 20/48/131，其中一个同时命中 R 和 I。这里只统计模板视图，未含其他组及运行时装配。尤其不能外推成全城实例数。全局组件无此类 Unit 挂载，需分开处理注册。

## 顺着资源走，跨实体的边与后继边分开画

~~~mermaid
flowchart LR
  clock[RCI 日周期] --> gen[生产与回收分配]
  gen --> stock[楼内垃圾]
  garage[车库] -->|派车| truck[运输事务]
  stock -->|收集| truck
  truck -->|卸货| buffer[中转库存]
  truck -->|回库| garage
  buffer -->|相连单元| dump[填埋库存]
  buffer --> burn[待焚烧]
  dump --> burn
  burn --> inc[焚烧炉]
~~~

1. **时钟与生产**。CE61EFBE / BAFAA264 / 9204F9AC 均为 day（12952639）、相位 0.25，按零点起算对应 06:00，rate 16。住宅成功分支还经过 59E3AD82。4114920D 分流至 6714275B 或 0EAAA3A6，再到 74A74AB3。后者从 RecyclingLevel（D0DDD4B1）的当前量和剩余容量动态填充垃圾与回收产量。EEE64A65 由 0C216562 × 10 初始化，库存容量由 0BF46DD7 × 10 提供。不能拿 999999 常数当产量。73BEAE71 检查垃圾，增加显示、2F207D6B 和全局 F66950A5。
2. **派车**。车库 D20AD617（rate 10，transport 615B06D6）经 BDB5CCE7 失败分支至 161D0B76，再到 116BBC8A。末条带 creates_transport，将一份 GarbageTruck 从本地转给载体，handler 54ABDF8C，目标序列 D7C62954、C2A99083、1DF67A75、863E2B94、52E54D1B。该条自身 transportId 为零，不能脱离上文单独编译成指定车型。每一个目标的顺序、life、speed 要保留，不推断必经站点。GarbageTruck 是资源 6A3BEFD7，GarbageTruckTransport 才是运输条目 615B06D6，其垃圾容量 5000。R1 变体 CF434881 的第四槽不同。
3. **收集与续行**。B53B3AB6 两个分支都接 C1F4C627。每次应用本地 Garbage −1、当前载体 Garbage +1、全局 GarbagePickedUpToday +1。E08882A3 按动态数量清理需求和显示。经 C1DC9158、1AEE25AE 分流，221BBF03 和 71360149 等选择不同运输目标。回收入口 82BB53DF → 0A3E269A 与此并行，可作为第二个原版对照。
4. **卸货**。E4172C1C 成功后接 12546C32（跨城来源检查、50 单位转移与收入），再接 9F4AE490（当前载体 Garbage −1，本地 DBF36F25 +1，运营位 29），B92BCD6D 重新指定目标，411748F1 用本地 DBF36F25 换相连建筑的 Garbage 并增加全局 GarbageInDump。失败后继 CCD57ECC 转入待焚烧。中转容量 50000。Nearby 在这一段切换了实体，直接连线会丢失信息。
5. **回库**。863E2B94 → B2AAA911 → 254127F6，车辆凭证归还，余货按载体库存写入 6A026388（GarbageInTruck）。161D0B76 可再装载。回收车 6F0E8180、85B197AF 也引用此槽，须保留所属实体。
6. **终端**。填埋 917B4014 消耗本地垃圾、全局库存，写两张 Map。CD8574C2 从相连单元吸收中转库存。05F05275 可由相连库存转待焚烧，C340564D → B15F899B → 3516B097 消耗待焚烧并增加每小时焚烧计数。处理、地图副作用和统计是独立可见的边。

## 复制清单与实际限制

保持原规则分支不裁剪，先给 plan.private 中 13 个资源、8 个 Sink、2 个 Transport 新身份。按资源操作、fromBin、动态倍率、运输和目标引用得到 50 条直接受影响的 UnitRule。反向传播到所有引用这些规则的前驱，新增 18 条仅需重连的记录。余下 36 条仍须审查。此为这组选定身份与边类型的下界，既非完整白名单也非 68 条就能运行的承诺。逐条理由见 plan.direct、plan.relink、plan.review。

| 处置 | 具体对象 |
|---|---|
| 新建并重定向 | 私有库存、车辆凭证、需求、显示、累计、接收入口、运输定义、对应非模拟绑定、规则及其后继、组件及挂载、私有全局行与重置规则。新服务设施使用新 Unit 和菜单身份 |
| 可复用实现 | 道路 handler 54ABDF8C、车辆父模板 48E0C600:2AA82017、周期定义、原生资源运算与调度。原有 RCI 作为参与者，另需验证增量挂载方案 |
| 明确选择共享 | 教育、回收、营业状态、公共服务、Simoleons、污染地图等城市接口。完整保留跨城玩法还需处理贸易入口、收益及统计 |
| 禁止盲目复制 | 全部 50 个全局行、整栋原版建筑、全城 RCI 同 ID 覆盖、所有共享状态位。避免把公共服务和回收一并重复执行 |

独立性仍有几处实质障碍。

- 73BEAE71 设置位 18/43，E08882A3 清除它们，垃圾 Sink 0A810F29 包含 18。10488425 与 607A5050 对回收设置/清除位 42/43。仅改 ID 仍可能串线。应确认可用位与读取者，或找到由独立库存表达需求的原生范例。
- 23 个 Sink 均有基础组定义和接收声明，10 个接收入口在当前切片外，见 boundarySinks。包含回收、跨城分支和多 handler 入口 52E54D1B。不能凭同一 ID 假设是可共享的终止节点。
- 另有 14 条切片外 UnitRule 引用 Garbage。SadnessFromGarbage 有 29 条外部引用，9C7DF8F9 同时消耗 HappinessToken 和该不满。尚未打通积压到不满的完整因果，不能直接承诺新抱怨。resource 表为空也可能为地图、无独立记录或其他组，不能自动补造。
- 新规则集发现与加载、全局组件注册、RCI 增量挂载、旧存档兼容仍未验证。保留原生 handler 的设计有数据依据，当前证据不足以确认零售版无 DLL 改动即可加载完整派生系统，亦未找到任意 Lua 回调入口。

## 给蓝图的最小表达

| 层级 | 节点及契约 | 原版样本 |
|---|---|---|
| 原语 | 周期/相位、事件入口、资源槽与容量、读取数量/余量、条件、同一条规则内的输入输出、状态位、成功/失败后继 | 生产三入口、74A74AB3、73BEAE71 |
| 运输原语 | 带上下文创建载体、指定有序目标、发布 Sink、接收当前载体、改派、访问相连单元 | 116BBC8A、C1F4C627、B92BCD6D、411748F1 |
| 事务子图 | 按容量转移并记账、清理需求、返还车队、余货回装、卸货分流 | C1F4C627、254127F6、E4172C1C 及其后继 |
| 模板 | 生产者、车库、卸货站、填埋、焚烧、全局统计，按角色嵌套 | modules 各条目 |

拼接时只让作者处理端口。编辑器从端口推导实体作用域、货物类型、库存声明、handler、调度上下文、成功/失败出口和私有命名空间。原子规则内的三项收集操作不得拆成三个独立时钟。重复执行先用周期、应用次数与有延迟的后继表达；不开放无界即时循环。Lua 可以先作为构建期生成相同图的作者工具，复用相同校验。

verify_garbage_network.py 覆盖三种时钟、生产路径、真实载体槽、错接回收车、误接相连单元、删除入口或后继、间接重连和共享缓存。校验只针对声明和选定的静态边，不证明路径可达、调度成功或库存永远守恒。
