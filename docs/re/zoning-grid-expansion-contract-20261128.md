# 大地图地块索引续研

## 本轮完成

新增离线 `probes/runtime/zoning_grid_contract.py`：逐文件记录九个 cZoningGrid 消费者的 SHA-256、相关行号及原文；可读现有 parcel-index 捕获 JSON，也可显式输入边界，回放插入锚点的旧区块夹取。新增五项回归检查。扩图规划另外列入地块存储/完整生命周期及句柄/查询清理两项契约。

原始来源为 `D:/ea-games/simcity_dev/new-cource/SimCity2013-source-tree/src/SC/cZoningGrid/` 的现有开发版反编译文件。本轮不做新二进制反编译，开发版地址不冒充零售地址。

## 具体结果

半海湾 ±4096 米，保持原 256 米空间单元，以保存的两个单位中心作**插入锚点代理**：

| 代理坐标 | 未夹取区块 XY | 原插入路径夹取后 XY |
| --- | --- | --- |
| (2139.64,-4021.85) | (24,0) | (6,0) |
| (3178.19,-4034.30) | (28,0) | (6,0) |

这复现旧记录的坐标层差异。实际插入使用地块四角最小值，单位中心不能证明真实地块句柄；脚本明确输出 polygonAndMaskVerified=false，不把回放当作正式地坪或 RCI 修复。

需要同时处理的消费者：构造、Init、Shutdown、析构、AddOrUpdateParcel、RemoveParcel、PointQuery、PolyQuery、ParcelQuery。九份文件均已找到，证据清单输出至 `tmp/map-expansion-20261128/zoning-contract.json`。

两个需要保留的细节：

- ParcelQuery 不只有最终 RemoveParcel：命中数量到达 maxHits 时另有直接访问 mChunks/mUnplacedParcels 并释放 slot 的分支。外置存储适配必须覆盖这个分支，防止临时地块清理访问旧容器。
- Init/Shutdown 的现有函数体清理49个chunk；不能想当然地声称同时清理了unplaced表。析构另行释放unplaced的slots/freeSlots，再销毁内嵌chunk数组。后续实现必须保留或明确核对这些不同生命周期语义。

2048、4096、8192 米在 256 米量化下分别有8、16、32个空间单元。**空间单元数不等于原存储chunk数**：原PointQuery查询相邻chunk，原插入将最后一格锚点夹到第6块并通过四象限掩码覆盖。不能单纯用ceil(side/256)替换每个7或6；需复原邻域、象限、32米掩码、超大地块fallback后再确定新布局。

## 复现

```powershell
python -m unittest discover -s probes/runtime -p test_zoning_grid_contract.py
python probes/runtime/zoning_grid_contract.py --source-dir "D:/ea-games/simcity_dev/new-cource/SimCity2013-source-tree/src/SC/cZoningGrid" --bounds -4096 -4096 4096 4096 --point 2139.64 -4021.85 --point 3178.19 -4034.30
cargo test -p sc-properties --lib
```

本轮五项Python检查通过；sc-properties库回归130通过、0失败、1项既有非地图actor资产测试忽略。未启动或注入游戏，未改包或EXE。证据清单完整不等于原生补丁可部署：nativePatchReady与runtimeVerified均保持false。

## 下一步接朋友引擎的具体位置

优先取得其cZoningGrid或替代空间索引实现、chunk/slot句柄布局、完整地块增删查接口，以及城市尺寸/环境隔离方式。当前可先用九消费者清单审查是否全覆盖，再以邻域与掩码回放验证；之后覆盖临时查询、达到命中上限、超大地块、移动跨chunk、拆除、进退城和重载。地表控制图/shader采样仍是独立链，不以索引修复代替渲染验收。

## 续作：邻域和掩码路由

新增 `zoning_grid_routing.py`，还原半开内部域的点查路由与显式掩码存储参考。现有源码中 AddOrUpdateParcel 用最小角选择chunk，尺寸两轴不超过256米时按边界光栅化到四张64位掩码；PointQuery按查询单元的奇偶选择四象限之一，并从前一个和当前chunk组成的最多四个邻块中找掩码命中。

PointQuery 的关键原式：`quadrant=(cellX%2)|(2*(cellY%2))`，`bit=1LL<<subY<<(8*subX)`。因此subX是64位掩码中的高维，不能按普通行主序把两个轴互换。插入的步长为 `mMaxParcelSize*0.125`，查询的细格步长由常数0.03125给出；两者在256米chunk宽度时才同为32米。这说明把chunk跨度放大却保留原查询常数会破坏掩码一致性。

由邻接窗口得到的**扩容候选布局**：

| 城市边长 | 256米空间单元 | 重叠chunk锚点 | chunk数 |
| --- | --- | --- | --- |
| 2048米 | 8×8 | 7×7 | 49 |
| 4096米 | 16×16 | 15×15 | 225 |
| 8192米 | 32×32 | 31×31 | 961 |

最后一个空间单元由前一个chunk的第二象限覆盖，因而无需把全部数字7机械换成空间单元数。该布局仍需原生适配与运行验证；没有宣称任意尺寸的原版模拟已通过。

参考存储支持显式四掩码的插入/更新、跨chunk移动、点查、命中上限、删除、reset和shutdown；它不模拟原生slot/free-list ABI。多边形光栅化、超大地块的unplaced分支、PolyQuery、ParcelQuery完整行为以及inclusive最大边界/子格索引8的移位语义尚未恢复，因此不能用它替代原生索引。

新增9项检查，加上前轮5项共14项通过。包括500个确定性随机点，对300条随机四象限掩码记录做全表扫描，以独立的2×2窗口包含关系比对索引结果；覆盖旧版7×7、扩展15×15/31×31、非正方形句柄跨度、掩码轴序、跨块移动、拆除和无效更新保留旧值。这个比较证明离线路由与窗口模型一致，不是与零售执行器逐位对拍。

复现：`python -m unittest discover -s probes/runtime -p 'test_zoning_grid_*.py'`。

带源文件SHA-256和关键行号的路由证据保存在 `tmp/map-expansion-20261128/zoning-routing.json`。

## 2026-11-29：掩码查询和临时查询生命周期

新增 `zoning_grid_queries.py`，将已有路由推进到明确的查询阶段：

- `cell_mask_query` 消费原生光栅化之后的有序 `(absoluteCell, mask)` 输入，查相邻区块并在本次查询内去重，对应 PolyQuery 的掩码消费阶段。完整验证输入后才查询，避免达到命中上限掩盖后续非法数据。
- `parcel_mask_query` 把现有记录解码为四个绝对单元，复用掩码查询。绝对单元约束避免远处具有相同奇偶象限的记录误命中。无截断时的候选集合与参考全扫一致；遍历顺序不等于原生 ParcelQuery，因此命中截断时不宣称有序结果等价。
- `temporary_parcel_query` 建模新临时记录的插入、查询、最终移除。正常返回、达到命中上限、异常均清理；拒绝占用已有ID。异常清理是离线宿主的约束，不声称原引擎存在相同异常机制。

新增7项检查，累计21项通过。包含150条随机记录各自作为查询，与绝对单元掩码全扫的候选集合对拍；跨单元去重、远处同奇偶不误命中、相邻块掩码不相交、临时记录的正常/提前/异常清理、既有记录保护与非法后续输入均覆盖。

本轮进一步核对超大地块：AddOrUpdateParcel.c:549–566 的尺寸超限分支进入 mUnplacedParcels；ParcelQuery.c:75–93 对此查询对象构造四角后直接转 PolyQuery。当前PointQuery/PolyQuery函数体没有直接遍历该表。不能把unplaced理解成自动参加所有查询的通用fallback；此分支是否有外部专用消费者、直接返回后临时unplaced记录的生命周期，仍需继续追踪。

多边形光栅化仍需取得静态表：插入读取Up0/Up1、Down0/Down1；PolyQuery读取另一组Up/Down。现有函数体有读取表达式，但本轮搜索到的头文件/数据文件没有相应表定义，因此未用自拟的几何算法替换。当前接口明确只接收光栅化之后的掩码，不能接原始四角并宣称完整PolyQuery已实现。

未修改原生EXE、游戏包、地图生产入口或其它会话代码。21项通过均为离线检查；原生逐位对拍、完整光栅化与游戏内RCI仍待完成。

## 2026-11-29：取得原始光栅表

上一节缺少表值的问题已经解除。新增 `zoning_raster_evidence.py`，直接从开发版 `SimCity.unwrapped.exe` 提取六张表，固定SHA-256为 `03045b870a3b3c405af72e0cd21c07aed1dfa9f08c0b8dd12aece4bcbf1f056e`，核对x86架构及ImageBase=0x400000。先验哈希，身份不符则不使用地址。

| 表 | 开发版VA | uint64项数 | 首组低/高字读取指令VA |
| --- | --- | --- | --- |
| insertUp0 | C649D0 | 17 | 821930 / 821937 |
| insertUp1 | C64948 | 17 | 821953 / 82195A |
| insertDown0 | C648C0 | 17 | 821B8D / 821B94 |
| insertDown1 | C64838 | 17 | 821BB0 / 821BB7 |
| queryUp | C647F0 | 9 | 820F72 / 820F79 |
| queryDown | C647A0 | 9 | 821071 / 821078 |

Capstone逐条确认上述12条指令均以ECX×8访问对应表的低/高32位。报告保留指令字节、表字节SHA-256与全部uint64值，位于 `tmp/map-expansion-20261128/zoning-raster-tables.json`。内容交叉核对：Up为0、1、3…255的低位前缀，Down为相应8位补集；插入的两个17项表分别对应16格范围的前8位和后8位。它们是从二进制读取后核对，非用公式猜测填表。

REA工具未在当前会话注册，`npx -y rea-agents@6.5.0 doctor --client codex --json` 因本机npm缓存package.json缺失退出；未改配置、未安装引擎。本节采用仓库已有PE/Capstone工具，证据类型为offline-pe-and-capstone，不标为REA Evidence。

新增错误EXE身份拒绝、真实六表十二引用提取与故意篡改表值检查。累计23项检查通过（本机真实开发版EXE测试实际执行，无忽略）。尚未做原生执行结果对拍，零售版地址也没有由这些开发版地址推定。

此外，全SC目录搜索发现 `cZoningGame/dtor_cZoningGame.c:109–114` 直接释放 `mZoningGrid.mUnplacedParcels` 的slots/freeSlots，类外也存在生命周期内联。因此九个cZoningGrid函数不是全部适配点，外置存储的清理还要覆盖拥有者析构与可能的内联访问。不能据九份函数齐全就报告原生迁移范围已闭合。

```powershell
python probes/runtime/zoning_raster_evidence.py --binary 'D:/ea-games/simcity_dev/[WIN] SimCity 2013 (Dev Beta) (v253660365) [2013-01-14] (PDB)/SimCity.unwrapped.exe' --out tmp/map-expansion-20261128/zoning-raster-tables.json
python -m unittest discover -s probes/runtime -p 'test_zoning*.py'
```

下一步可依据已提取表值逐段恢复光栅化，随后用真实地块四角及原生记录做对拍。外置索引的拥有者析构也纳入回归范围。

## 2026-11-29：查询多边形到掩码的首条完整离线链

新增 `zoning_polygon_raster.py`，由已提取queryUp/queryDown表恢复PolyQuery.c:367–535的单元光栅化：current−previous方向、短边平方长度阈值0.1、近竖直边±2^-23分支、正X边的previous锚点和截距+32、负X边的current锚点、按dy方向调整扫描起点，以及逐步float32存储/向零截断。四象限插入光栅化尚未接入。

`polygon_query` 现已贯通“顶点→单元掩码→邻块索引→去重候选”离线链。保留原生有向半平面语义：不会自动翻转顶点顺序，不替换为通用凹多边形填充；边界覆盖是保守子格候选，并非精确几何相交。

本阶段仅接受3–128个有限顶点、位于地图闭边界内的多边形；地图外裁剪、原生非法输入、特殊浮点状态、插入光栅化与原生ABI仍未覆盖。每一步float32是模型约束，不等于已经核清原函数所有FPU状态。

新增6项检查，累计29项通过。包括整单元矩形与反向顶点对照、子格边界保守覆盖、8192米外圈的跨单元查询、斜三角形顶点循环移位、重复零长度边、整单元平移、地图最大边界和非法输入拒绝。此次未修改Rust代码或生产入口，故运行受影响的Python检查；原生执行逐位对拍仍待进行。

六表与十二指令证据同时保存为仓库fixture `probes/runtime/fixtures/zoning-raster-dev.json`，查询光栅化测试不再依赖tmp目录且不因缺fixture跳过；真实EXE提取测试仍要求本机固定身份文件。fixture保留源EXE哈希、各表字节哈希和读取指令证据。
