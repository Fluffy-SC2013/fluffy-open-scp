# 行为规则闭包切片、属性特化求值与 RCI 配方缺口复核（2026-11-29）

本文回应 [behavior-template-extraction-community-review-20261129.md](behavior-template-extraction-community-review-20261129.md) 与 [rci-recipe-closure-audit-20261129.md](rci-recipe-closure-audit-20261129.md) 提出的两类核心问题：
1. 如何补齐现有静态探针未跟踪的隐藏依赖边，在完整求值装配覆盖、动态槽位与规则属性特化后，对任意原版建筑自动切出干净的最小业务闭包；
2. 逐项核实当前生产配方中的两个具体缺口：**住宅 `0x933F0FBF` 入住与废弃混合状态包能否拆分**，以及 **地面酒店 `behavior_hotel.rs` 自定义房数 `0x0E2660C6` 与其余 4 个经营参数（`0x0A7917CB`、`0x0AB985AA`、`0x0E5468F3`、`0x0E5467E7`）及现金/利润账本的精确耦合关系**。

配套离线工具与单元测试：
- [behavior_closure_slicer.py](../../probes/runtime/behavior_closure_slicer.py)
- [test_behavior_closure_slicer.py](../../probes/runtime/test_behavior_closure_slicer.py)

---

## 一、`cEcoUnitRule` 完整结构与提取工具必须跟踪的依赖边

对照 `SimCity.exe` 中 `cEcoUnitRule` 拷贝构造（`0x005FFD30`，内存大小 `0x9C` 字节）、规则执行（`0x006201E0..0x00620A5A`）与 `cEcoUnitTemplate` 装配初始化（`0x00620DF0`、`0x006220E0`），`AEB 5.2.14` 中每条 Unit Rule 的 36 个序列化字与隐藏边完整对应如下：

| 依赖类别 | 二进制结构 / 属性位置 | `SimCity.exe` 核验地址 | 此前静态分析遗漏点与漏掉后的后果 |
| --- | --- | --- | --- |
| 规则尾部与无资源操作中转节点 | `raw[18..19]` = `success_delay / success_rule_id`（`+0x48/+0x4C`）；`raw[22..23]` = `fail_delay / fail_rule_id`（`+0x58/+0x5C`）；`raw[33]` 变长 `transport_ops` 之后才是 `raw[34]` `transport_id`（`+0x94`）与 `raw[35]` `handler_id`（`+0x98`） | `0x005FFD30`、`0x00601503`、`0x00601570` | 按“有无 `ResOp`”过滤会误删返家中转规则（如住宅 `0x5102FDFA -> 0x363704B5`、酒店退房入口 `0x75167B09`、商场返程 `0xC2BF00DB`） |
| 64 字节 `FlagsPayload` 状态位门控与写回 | `pool[raw[13]..+64]` 为 `8 × u64 LE`：`(unit_mask, unit_expected, unit_clear, unit_set, global_mask, global_expected, global_clear, global_set)`，配合单位初始标志数组 `0x0A88D179`（位号 `b -> 1ULL << b`） | `0x00620233`、`0x0061E74D`、`0x00620EBD` | 全库 3,294 条规则带 `FlagsPayload`；忽略它会把被动标志跟随者误判为主动触发器，或把整栋宿主生命周期通过共享位拉进业务闭包 |
| 完整入口表（22 个事件槽 + 玩家开关） | 周期 `0x08080D58..5A`；生命周期与自定义事件槽共 **22 个**：`0x08327D48..0x08327D5D`（`cmp esi, 0x16`，含槽 `12..21` 动态属性绑定）；玩家面板开关回调 `0x0C614160`；sink 接收表 `0x0A2725CE / 0x0A2725CF / 0x0AF38802` | `0x00621088..0x00621191` | 此前仅扫到 `0x08327D5C` 且未含 `0x0C614160`，会漏掉槽 21 与玩家手动开关触发的清理规则 |
| 两套动态槽位表 + 初值容量截断 | 固定槽 `0x07E0AD23 / 0x07E0AD24 / 0x08635E12`；**动态容量三元组 `0x0A6FE749 / 0x0A6FE74A / 0x0A6FE74D`**；**动态初值三元组 `0x0A6FE74B / 0x0A6FE74C / 0x0A6FE74E`**；全部加载完毕后将每个槽初值截断到 **`[0, capacity]`** | `0x00621380`、**`0x00622694..0x006226C5`** | 当动态初值改大但固定容量 `0x07E0AD24` 未设动态覆盖时，初值在 `0x00622694` 被静默截断；且运行期 `output > input` 的规则在剩余容量不足时直接判定失败（`0x0062015A`） |
| 装配覆盖次序与 `SpecialiseUnitRule` | 每个属性包先沿 `0x00B2CCCB` 展平继承（子类覆盖父类）；`cEcoUnitTemplate::Init` **先加载主 Unit 包，再按 `0x0A0209A2 -> A3 -> A4 -> A5` 顺序加载未出现在 `0x0A0209B2` 中的 bundle**（含跨包同 instance 扩展记录，如 `0x94480760@SimCityDLCEP1`）；`SpecialiseUnitRule` 始终读取**主 Unit 最终有效属性表**求值 `operation 0..29` 与 `data8 0..6` | `0x006220E0`、`0x00601180`、`0x005FBA70` | 仅抄规则或 bundle 而不迁移主 Unit 上的特化属性，会使规则回退到模板默认常量 |

### `SpecialiseUnitRule`（`0x00601180`）与 `ApplyData8`（`0x005FBA70`）精确语义

- **浮点取整**：`round_half_to_even(prop_val * multiplier + addend)`（通过 `+ 12582912.0f` 魔数舍入实现，`0x0060137B`）；若主 Unit 上缺失该属性，**保留规则原值不变**。
- **`operation` 映射**：`0..4` 改条件阈值；`5` 改 `min_scale`（`raw[15]`）；`6` 改 `max_scale`（`raw[16]`）；`7..10` 改 `local/nearby/map/global` 第 `data16` 条 `ResOp` 的数量；`11..14` 用 `Key` 属性替换 `local..global` 第 `data16` 条 `ResOp` 的资源 ID；`15` 改 `map_quadrant`（`raw[14]`，截断到 `0..3`）；`17` 改 `spawn_offset`（`Vector3`）；`18/19` 改 `success_delay / fail_delay`；`26` 用 `Vector2` 改第 `data16` 条 `transport_ops` 的 `(life, speed)`（如商场 `0x0ACFFA64`）；`27` 改第 `data16` 条 `transport_ops.sink`；`28` 改 `spawn_unit_id`；`29` 改 `transport_id`。
- **`data8` 映射（`0x005FBA70`）**：`0 -> in=v`；`1 -> out=v`；`2 -> in=v, out=v`；`3 -> in=-v, out=0`；`4 -> in=0, out=~v`（即 `-1 - v`）；`5/6 -> in=v, out=~v`。

---

## 二、为什么朴素反向闭包会拉入整栋建筑，以及如何切出干净闭包

在原版中收入酒店样本 `0x528D052D` 上，若直接从空房槽 `OpenGuestsW2`（`0x4E35BFA5`）做无边界反向闭包，可达规则共 `1,657` 条，反向切片仍拉入 **`1,467` 条规则（横跨 49 个 bundle）**。`behavior_closure_slicer.py` 定位到造成传染的**两类桥接点**：

1. **跨组件的 `unit_flags` 全局寄存器共享**：`[unit + 0x200]` 的第 `11`（废弃）、`13`（施工）、`14`（激活/占用）、`15`（废墟）、`19/20/22/29/41` 位由整栋宿主的生命周期、水电、火灾、辐射、利润检查共同读写。提取业务组件时，**跨 bundle 的宿主生命周期标志必须声明为外部宿主接口（`external_unit_flag_required`），仅展开组件内部自设自读的标志位**。
2. **退房树上的 3 个跨业务可选桥接槽**：
   - `0x75167B09 -> 0xB8510D58` 检查本地槽 `0x8FB115F3`（僵尸感染房客标记），该槽由僵尸包 `0xC0672F54` 的规则 `0xC91C8138`（吃掉 `GuestW2` 并归还 `OpenGuestsW2`）写入，进而经 `0xC84B6870` 桥接到工人/水电/利润全链；
   - `0x6B2532D1`（纪念品退房分支）检查 `SouvenirsW2`（`0x6AE939A6`）与 `OpenShoppers`（`0xCE6E3D2D`），其中 `SouvenirsW2` 在换班包 `0xD07C5A04` 尾部规则 `0xA02D6F9C` 中被刷新，进而桥接到整套商业排班链。

当排除僵尸包 `--exclude-bundle 0xC0672F54` 并将上述 3 个可选跨业务槽声明为外部切口（`--cut-bin 0x8FB115F3 --cut-bin 0x6AE939A6 --cut-bin 0xCE6E3D2D`）后，`0x528D052D` 的住宿业务闭包立刻从 **`1,584` 条收敛为精确的 `18` 条规则、仅保留 `4` 个组件**：
- `0x729A6626`（客房槽 `GuestW2 / TotalGuests / OpenGuestsW2` 声明、入住 sink `0x774570F5`、退房 sink `0x75167B09 -> 0x4AA6CB60` 及全部分支回退链，自动保留零资源操作中转规则 `0x75167B09` 与 `0x95BAEBB6`）；
- `0x362087BD`（声明退房分支门控槽 `0x0BFA0784`）；
- `0x2B5A2BAF`（声明 `ProfitToken` `0xCF526BAE`）；
- `0xC3EC8B4D`（声明 `HappinessFromTouristCustomers` `0x73B4629D`）。

---

## 三、住宅 `0x933F0FBF`（`PLOP_STATE`）逐根与逐槽核查结论

对比可放置住宅状态包 `0x933F0FBF`（柯潘大厦 `0x4DC31F9B` 与 `behavior_residence_d3.rs` 使用）和生长住宅状态包 `0x182D2924`：

### 1. 为什么不能按名称整包剔除 `0x933F0FBF`？
`0x933F0FBF` 声明了 13 个固定本地槽，其中多项被住宅核心业务直接消费：
- **`0xF168C300 (Vacant)`（初值 `1`）与 `0x4527C498`（初值 `0`）**：住宅迁入包 `0x999F8484` 的规则 **`0xED171D40`** 必须消费 `Vacant`（`999999 -> 0`）并写入 `0x4527C498`（`0 -> 999999`）才能完成入住！（对比生长包 `0x182D2924`：`Vacant` 初值为 `0`，并在槽 1 挂载 `0x6F51DACC` 置 `UnderConstruction = 1` 及标志位 13 `0x2000` 阻塞直接入住。）
- **`0xBB776ED8`、`0xA0CE19DC`、`0x16D88215`**：分别被 `0x999F8484`（`0x337A4D2F`）与家庭核心包 `0xD4C30C02`（`0x8F3C9FF7`、`0xE1F43EA2`）读取清零。
- 槽 10（`0x08327D52`）中的 **`0xB4B7A614`**（`unit_flags & 0x400000` 时清退旧状态并恢复 `Vacant = 1`）与 **`0x11B97B74`**（`unit_flags & 0x4000` 时置 `0x4527C498 = 1`）负责关停重开与入住状态同步。

### 2. `0x933F0FBF` 中的废弃与废墟规则能否触发自发废弃？
逐根解码 `0x933F0FBF` 全部 7 条规则证明：**它不包含任何废弃或废墟的主动触发条件，两条写者均为受外部标志位门控的被动同步规则**：

| 入口属性 | 规则链 | `FlagsPayload` 门控条件 | 职责判定 |
| --- | --- | --- | --- |
| `0x08080D58` | `0x928917B5` | 无前置掩码，清 `0x4000`（位 14）并排空 `0x4527C498` | 空置/入住复位 |
| `0x08327D52` | `0xB4B7A614` | 要求 `unit_flags & 0x400000 == 0x400000`（位 22） | **重开/空置恢复**：清 `Abandoned / UnderConstruction / 0x4527C498`，写 `Vacant = 1` |
| `0x08327D52` | `0x11B97B74` | 要求 `unit_flags & 0x4000 == 0x4000`（位 14） | **入住同步**：清 `Vacant / Abandoned`，写 `0x4527C498 = 1` |
| `0x08327D52` | `0x7B8C1FF3` -> fail `0xD2E2D8C6` | **严格要求 `unit_flags & 0x800 == 0x800`（位 11）** | **被动废弃跟随者**：仅当外部规则先置位 `0x800` 时才写 `Abandoned = 1`；位 11 为 `0` 时经 `0xD2E2D8C6` 扣减全城废弃计数 |
| `0x08327D52` | `0x07A8466B` -> succ `0x1D0EC877` | **严格要求 `unit_flags & 0x8000 == 0x8000`（位 15）** | **被动废墟跟随者**：仅当火灾烧毁规则（如 `0x77E27A15`）先置位 `0x8000` 时才写 `Rubble = 1` |

因此，只要排除了主动置位 `0x800` 的周期惩罚包（如利润/租金/辐射废弃触发器），保留原版 `0x933F0FBF` 不会主动把住宅变成废弃建筑，同时还能完整保留 `Vacant = 1` 初值与重开恢复路径。

---

## 四、地面酒店 `behavior_hotel.rs` 五个规模参数与经营账本复核

### 1. 客房来源互斥、利润 Token 与城市现金的归属证明
- **独立地面酒店（`0x729A6625/6/7`）vs 赌场客房模块（`0x352F4263`）**：`0x729A6626` 通过 `0x0A6FE74B/4C/4E` 在本地直接把 `OpenGuestsW2` 初始化为 `1.0 × 0x0E2660C6`；而赌场住宿包 `0x352F4263` 将 `OpenGuestsW1..W3` 初值设为 `0`、容量设为 `2147483647`，完全依赖外接客房模块注入空房。两者同时注册相同的接待 sink（`0x729A6626` / `0x8645F30B`），严禁在同一 Unit 叠加。
- **利润 Token vs 市政现金**：地面酒店属于私营商业 RCI 机制——入住链 `0x774570F5 -> 0x82DBB772 / 0x5AECE3FA` 写的是本地经营利润 **`ProfitToken`（`0xCF526BAE`，每位房客 `+2` 或 `+1`）**，不直接写市政现金槽 `Income`（`0x107FCDCC`）或巨塔商场账本 `0xDD6E83EC`（`0xBE2C0EB3 / 0xD9108DD9`）；城市财政收入来自商业税结算。
- **跨包同 ID 隐患提示（`0x94480760@SimCityDLCEP1`）**：`behavior_hotel.rs` 虽已排除 `0x6827D126`（`RCI_PROFIT_CYCLE`）并置标志位 `23`，但保留的货运包 `0x94480760` 在安装未来之城（`SimCityDLCEP1`）时会额外叠加同 ID 扩展记录 `61EFC700:94480760`（OmegaCo 加盟链 `0x7246F406 -> 0x03231C7F -> 0xCCF91580 -> 0x7362794B`）。若酒店被无人机转化为加盟店且 `ProfitToken` 耗尽，`0x7362794B` 检查的是**标志位 `20`（`0x100000`）而非位 `23`**，仍会置位 `0x800`（废弃）。

### 2. 五个规模参数的消费者全表与缩放建议

扫描 `behavior_hotel.rs` 全部 17 个启用 bundle 后，5 个属性的活动消费者与量化影响如下：

| 属性 ID | 当前 `behavior_hotel.rs` 写法 | 17 个启用 bundle 内的全部活动消费者 | 是否会导致客房超售？ | 联动修改建议 |
| --- | --- | --- | --- | --- |
| `0x0E2660C6` | `self.rooms`（限制 `1..=1000`） | `0x729A6625/6/7` 动态初值：`OpenGuestsW* = 1.0 × 0x0E2660C6`；固定容量 `0x07E0AD24 = 1000`（无动态容量覆盖） | **不会超售**（`0x774570F5` 要求 `in=1 OpenGuestsW*`；退房两分支互斥且各扣 `1 GuestW*`）。但若 `rooms > 1000`，会被 `0x00622694` 静默截断为 `1000` | 保持 `self.rooms` 及 `1..=1000` 上限（除非同步自制客房 bundle 提高 `0x07E0AD24`） |
| **`0x0E5468F3`** | `native_rooms * 8.0`（W2 固定 `544.0`） | ① `0x2B5A2BAF` 动态容量：**`ProfitToken (0xCF526BAE)` 等 4 槽容量 `= 1.0 × 0x0E5468F3`**；② `0xE62ECB66` 规则 `0x9C6E4AD8 / 0xFF3FA5A9 / 0x3B76E465`：`0.25 / 0.50 / 0.75 × 0x0E5468F3` 利润合意度门槛；③ `0x94480760@EP1` 规则 `0x03231C7F`：`0.1 × 0x0E5468F3` | 不超售客房，但**会截断利润与快乐反馈**：当 `rooms = 500..1000` 时，`ProfitToken` 容量仍锁在 `544`，仅约 **255~272 次入住**即满仓，后续房客触发 `0x82DBB772 -> 0x5AECE3FA` 因无剩余容量直接失败（`0x0062015A`），丢失 `ProfitToken` 与游客快乐度；当 `rooms = 20` 时，`136` 的合意度门槛又过高 | **改为按 `f32::from(self.rooms) * 8.0` 联动缩放** |
| **`0x0AB985AA`** | `native_rooms / 2.0`（W2 固定 `34.0`） | ① `0xD07C5A04` 换班启动规则 **`0x4F8F0BED`**：发放初始 `ProfitToken += round(1.0 × 0x0AB985AA)`；② `0x2B5A2BAF`：`ProfitTokensToRemove` 容量 `= 0.5 × 0x0AB985AA`；③ `0xE62ECB66`：生长升级桶 `0x7DD2B9AF..AA` | 不影响客房；但若仅缩放 `0x0E5468F3` 而不缩放 `0x0AB985AA`，当 `rooms ≤ 4`（`ProfitToken` 容量 `≤ 32 < 34`）时会导致 `0x4F8F0BED` 因容量不足失败 | **改为与 `0x0E5468F3` 同步按 `f32::from(self.rooms) / 2.0` 缩放**，保持原版 `16 : 1` 比例不变量 |
| `0x0A7917CB` | `native_rooms`（`76 / 68 / 60`） | `0xF90C8A94`（8 个水电/污水/垃圾槽容量 `× 1.0`）与 `0x234B6693`（工伤槽 `Injury*` 容量及瘟疫规则 `0x45F7E03F/C/D`） | 与客房无关 | **保持与 `rooms` 解耦**（继续沿用 `native_rooms` 或绑定劳工/水电规格，避免 1000 房把市政水电垃圾负载放大 15 倍） |
| `0x0E5467E7` | `native_rooms * 8.0` | 仅 `0xE62ECB66` 自长密度升级桶 `0x7DD2B9AB`（容量与初值 `× 1.0`） | 可放置酒店无规则消费该桶 | 保持现值或随 `rooms * 8.0` 均可（运行期惰性） |

---

## 五、复跑命令

从仓库根目录运行：

```powershell
# 1. 运行闭包切片与特化求值单元测试（6 项）
python -B -m unittest probes/runtime/test_behavior_closure_slicer.py

# 2. 对本地游戏目录与 SimCity.exe 镜像执行 0x933F0FBF、酒店 5 参数与零资源中转规则完整复核
python -B -m probes.runtime.behavior_closure_slicer `
  --game-root "D:\OriginGames\SimCity" `
  --exe "path\to\SimCity_or_unpacked_dump.bin" `
  --out "tmp/behavior_closure_audit_report.json"

# 3. 对任意原版建筑执行最小业务闭包切片（以 0x528D052D 地面酒店空房槽 0x4E35BFA5 为例）
python -B -m probes.runtime.behavior_closure_slicer `
  --game-root "D:\OriginGames\SimCity" `
  --slice-unit 0x528D052D `
  --exclude-bundle 0xC0672F54 `
  --cut-bin 0x8FB115F3 --cut-bin 0x6AE939A6 --cut-bin 0xCE6E3D2D `
  --target-resource 0x4E35BFA5 `
  --out "tmp/slice_528D052D_minimal.json"
```
