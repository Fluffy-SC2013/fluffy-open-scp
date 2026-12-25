# 英雄与恶棍 DLC 的 UnitRule 后继引用

本地 Rust 的 `RuleCollector` 接收预编译器回调，记录规则头、引用语句及各自的宏调用位置。收齐指定源文后，`finish` 按忽略 ASCII 大小写的名字查找 UnitRule 定义，支持向后声明。目标唯一时返回定义索引，多义时保留全部候选，缺失时保留原名和引用位置。索引仅属于本次源文集合。

沿用[双入口实验](argscript-rust-includes-20261129.md)的文件名映射和八项符号时间绑定。两个入口分别预编译，合并到同一个定义索引。334 条规则中，共发现 311 处有目标名的后继语句，284 处指向唯一定义，27 处在输入范围内找不到目标，无多义引用。逐条核对了 Python 展开行中的所属规则、指令、目标名，以及按 UnitRule 名字独立查找的结果。

`chain` 同时用于成功和失败分支，统计中每处语句计一次。`onSuccess -createUnit PanicMarker (0,0,0)` 只有创建动作；`PanicMarker` 属于 Unit 依赖。带后继名和创建动作的组合只将位置参数列入规则链接。

### V 博士车库

`HeroVillainRules.er2` 第 102 行实例化车库宏。第 73 行的 `chain` 将 `VillainGarage_Destroy` 连到第 75 行定义的 `VillainGarage_Destroy_CheckUnlock`。第 77 行的点数检查展开为 3000；第 78 行的 `onFail` 连到第 80 行定义的 `VillainGarage_Destroy_Relock`。实验室在第 103 行调用同一宏并生成另一组规则名，点数门槛为 6000。

### 待补源文

27 处未解析引用涉及六个名字。仅凭本次结果无法确定提供它们的包和加载顺序。

- `CriminalTarget_PoliceArrestCriminal_ClearCriminalResources`
- `CriminalTarget_ReturnRegionalCar`
- `CriminalTarget_TurnOffCrimeAlert`
- `Evacuation_BeginDisasterEvacuation`
- `Flammable_CleanupFire`
- `Injury_CheckForPlague`
