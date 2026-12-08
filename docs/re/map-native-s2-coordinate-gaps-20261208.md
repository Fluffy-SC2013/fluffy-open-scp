# 原生 8K s2：中央地形、地面与分区调查

## 用户运行证据

2026-12-08 用户确认兰州 s2 能在未修改的正版 EXE 下进入城市，外围可铺道路。
实装地图 SHA-256：`a1318e4031d595a5383dddb327f886924c19a80fe868fbb48ca8ecb6c3aec4bf`。
这证明此安装环境的无 Frontage 加载链成立，不代表整个 8K 城市机制已验收。

剩余现象：中央 2048 米有等比例缩小地形覆盖、中央道路判定异常、建筑地面缺失、RCI 无法绘制。
用户进一步确认资源在正确位置存在；除风力外资源图层显示被缩到中央。不得为修显示而移动资源数据。

## 补丁是否遗漏

`crates/sc-map/tests/native_surface_audit.rs` 只读实际部署包，对照正版 `SimCity_App.package`
生成当前 `runtime_targets::surface_entries(8192)` 的预期改动。
8 个 RenderScript 和 4 个像素 shader 库的全部必需改动字节存在：每个 RenderScript 49 字节、每个 shader 库 587 字节。
这涵盖控制图尺寸、采样修复、controlDecalPS 及已有 lot/overlay/selection UV 修正。
不是完整 shader 库逐字节等价：库中非本补丁范围的版本差异存在，不能误报为漏补丁。
SimCityData 顶层其他包未发现这 12 个 TGI 的第三方覆盖者；此检查不证明运行中 GPU 实际选用哪个程序。

## 中央缩小地形：城市写回区域的覆盖范围

仓库反编译来源 `docs/source-code/SimCity-dev-ida.c:229938`，`cTerrainPage::StampTheMaps`：

- 区域 tile 宽度为 `2048 * (1 << mip)`，这是区域瓦片单位，不应一概乘四。
- 城市来源左下角却固定使用 `mPosInRegion - 1024`。
- 写回宽度固定为 `1 / (1 << mip)`；因此覆盖的世界宽度仍是 2048。
- 完整 GroundSurface 高度纹理及 combinedEcoMapRT 被写入上述范围。

该公式能解释为何完整 8K 城市图被缩成中央 2K 的一份；扩大配置中的 FlatScale 并不改变此函数的写回几何。
旧 `probes/runtime/edgewater_surface_stage.py` 的 stampHalf/stampWidth/stampAlign 补丁正是在单独修此路径；s2 没有承接它。
这是源码与截图相吻合的原因定位，尚未通过修改单一变量的正版运行实验确证。

## 建筑地面：控制图生产投影仍为原版范围

同一来源 `cGraphicsZone::DrawLayer`（853318 行）在 top-down 分支创建 `SetOrthoView(1024,1024)`。
`cGraphicsGame::RenderPathsTopDown`（756905 行）也独立使用该范围。
地图包现有 UV 修复将消费端改为 `1/8192`，但不会自动改变 CPU 创建的俯视相机与裁剪。
因此“控制图分辨率扩大 + 采样 UV 扩大”并不保证生产端覆盖全城；这是地面缺失需继续验证的具体断点。
旧 `edgewater_control_stage.py` / `half_coast_stage.py` 另有 controlExtentX/Y 修正，不在 s2 配置补丁中。

## RCI：PlayArea 扩大不等于分区索引扩大

同一来源：

- 809585：`cZoningGame` 用 PlayArea 初始化索引，但最后参数始终为 256 米。
- 1073589：`cZoningGrid::Init` 只清理 49 个分块。
- 1074530 附近：AddOrUpdateParcel 将按 256 米计算的索引强制夹在 0..6，线性槽位 `x + 7*y`。
- 1073424：PointQuery 除了分块范围，还有每 32 米的固定 mask 坐标；只增大分块尺寸也不完整。

现有 coordinate_replay 对 s2 的 ±4096 范围重放：中心 `(0,0)` 理应索引 `(16,16)`，实际插入 `(6,6)`；
`(2048,0)` 理应 `(24,16)`，也落入 `(6,6)`。二者的局部偏移为 2560/4608 米，远超原 mask 范围。
这证明现有索引算法不适配扩大的范围；不是资源缺失，也不只是分区颜色没显示。
回放没有捕获用户此次鼠标操作和真实 parcel，不能声称每次放置失败都已逐指令确认。

## 验证与下一步边界

- 实装 surface audit：1 条通过。日志 `tmp/map-native-packaging-20261208/s2-surface-audit.log`。
- 现有 zoning_grid_contract / zoning_grid_queries / zoning_polygon_raster / zoning_raster_evidence：20 条通过。
- 坐标回放：`tmp/map-native-packaging-20261208/s2-zoning-replay.json`。
- 未启动游戏、修改 EXE、替换地图、移动资源图层或更改用户存档。

后续无 EXE 修改路径需分别解决 stamp 的生产范围、控制图生产/消费投影、分区索引存储和查询。
应先检查可配置的 RenderScript/material/native 接口；找不到入口不能假称改一项 package 属性即可解决。
以上源码是开发版反编译与旧修复的交叉证据，不把其地址当成当前正版地址。

## 社区零售版资料复核与修正

用户提供 `opensc5_map_copy-20261207T114007Z-1-001/opensc5_map_copy`，实际为反编译函数和符号资料，
不是成品 8K 地图或打包工程。manifest 标记来源为 `SimCity.decrypted.exe`；不能据此宣称与当前正版二进制相同。
资料留在用户原目录，不把反编译正文复制到仓库。9 个关键文件的 SHA-256 保存于
`tmp/map-native-packaging-20261208/community-source-audit.json`。

### 地面投影结论收窄

零售版资料 `SC/cGraphicsGame/RenderPathsTopDown.cpp:52` 调用公共
`SetupOrthoViewForControlMap`，与上文开发版直接传入 1024 的形式不同。
`SC/global/GetOrthoOffset.cpp:35` 将输入世界宽度的一半作为正交半幅，纹理分辨率则参与像素对齐偏移。
该资料的 SetupOrthoViewForControlMap 反编译丢失了 GetOrthoOffset 的两项实参；其自身也有 ABI 警告。
所以目前既不能断定零售版此处固定 2048，也不能反过来宣称存在可直接配置的宽度属性。
需核验调用指令和真实宽度来源；增大 RenderTarget 分辨率本身不能证明世界范围已经改变。

### RCI 获得零售版交叉证据

`SC/cZoningGame/StartGame.cpp:102` 仍以 256 米初始化索引；`SC/cZoningGrid/Init.cpp` 清理 0x31=49 个分块。
PointQuery 与 AddOrUpdateParcel 保留 0..6 分块限制和 0.03125（1/32）局部遮罩换算。
`FindLotContaining.cpp:30` 在索引不活跃时不会全表扫描，而是返回无命中；禁用索引不是可用替代方案。
这些与之前离线回放一致，支持“扩大 PlayArea 未同步扩大分区查询机制”的判断。

### 中央地形仍有资料缺口

names 表给出 StampTheMaps 符号，但 decompiled_src 没有对应函数正文。
CopyHeightAndEcoMaps 是另一条复制路径，不能用它代替 stamp 的几何逻辑。
因此中央地形原因仍以开发版公式、旧实现及用户截图相互印证，尚缺当前正版该路径的运行证据。

### 当前机器核验边界

只读查看当前正版磁盘文件在社区符号地址处未得到可对应的正常函数，不能直接使用社区 VA。
随后一次只读进程查询失败（WinError 87；之后 SimCity 进程已不存在），没有获得运行中指令或参数。
未启动游戏、请求远程执行、写入进程、修改 EXE 或替换 s2 包。

## 正版运行指令采集（用户手动运行只读脚本）

用户在城市内以具备读取权限的终端运行受限采集脚本，输出
`tmp/map-native-packaging-20261208/retail-live-code.json`。
SHA-256 `3f5ec2fc227166b201bdd719524d28cd9789aaba9991abe7e4e378e39d83b08b`。
PID 24780，模块基址 0x400000，大小 13033472；两个枚举项的路径、基址和长度完全相同，去重后为一个映射。
EXE SHA-256 仍为 `4e5f136a7bf58a52c4b97ed9c9a615a118d4a696e13aa8caa6a0a51fd4516d35`。

实际指令与社区标注存在偏移，不能直接复用社区函数入口：

| 路径 | 当前正版运行中指令证据 | 结论范围 |
| --- | --- | --- |
| 控制图投影 | 0x6824E3、0x682501 均为 `fld [0xD23738]`，随后将值写到栈上传入 0x67E440；计算结果再交给 0x43AFD0 | 两轴输入来自同一固定地址，不能把反编译遗漏实参误解为动态 PlayArea 宽度 |
| 城市写回 | 0xC0A68A 加载 `[0xD037FC]`，随后从城市位置两轴减去该值，再算相对区域页坐标和归一化写回宽度 | 与开发版 stamp 半幅公式吻合；不是重新生成了另一张资源地图 |
| 分区分块 | 0x8608FB `push 0x31`，同一构造调用还传入元素大小 0x24 | 当前正版也固定构造 49 项，不只存在于社区资料 |

四处指令字节断言通过。当前磁盘 EXE 的 0xD23738、0xD037FC、0xD229EC 分别为
2048、1024、-1024。这里明确区分：函数指令来自运行内存，浮点常量值来自同一 EXE 的磁盘数据段，
尚未采集这些地址的运行内存值，也没有记录当前绘制调用的实参或活动对象。
结合未改 EXE 的部署身份和旧实现，这进一步支持三个坐标契约缺口；不是修复或最终运行验收。

包内已有 shader 修改并不能自动扩大 CPU 的 stamp 几何、俯视投影及 zoning 存储。
后续若采用 shader/material 替换，需要同时证明生产端、消费端和碰撞读回一致；
若考虑运行时扩展，必须明确其与纯 package 配置方案的区别，不以“不改磁盘 EXE”掩盖运行代码改动。

## 完整快照与离线运行库原型

用户已明确允许 SCMOD 内置共享运行库、运行时适配，但磁盘 EXE 保持不变。
用户再次运行只读采集，生成 `retail-module-snapshot-latest.json` 指向的完整代码与只读常量快照。
代码段为 9,355,511 字节；逐段校验长度和 SHA-256 后，三个语义锚点在完整代码中分别唯一命中。
运行内存常量已确认是 2048 和 1024，补齐前一节只有磁盘常量的证据缺口。
该快照不包含堆、活动城市对象或存档；唯一命中不能单独证明所有调用场景适用。

新增 `probes/runtime/map_runtime_surface.py` 生成六个受私有开关控制的 trampoline 原型：

- 控制图两轴世界宽度：2048 → 8192。
- 城市 stamp 半幅：1024 → 4096；归一化覆盖宽度乘 4。
- stamp 两轴像素对齐输入：2048 → 8192。

区域页自身的 `2048 << mip` 保持不变；不修改共享常量、不放大垂直 near/far，
也不移动已正确分布的资源模拟数据。采用函数内局部运算，避免全局替换常量的影响。
原始指令先执行，再保存标志位、检查开关、执行缩放、恢复标志位并返回，
因此 ESP 相对操作数不会因压栈而错位。关闭或未知开关值走原计算。

`map_runtime_zoning.py` 以已解析构造入口为锚点，验证六个方法的指令边界、对象尾字段数量、
27 个常量操作与 4 个步长操作，然后生成独立代码副本与 34,656 字节存储布局。
原型把 7×7 扩为 31×31；保留 256 米分块和 32 米遮罩精度，不把分区网格简单等比拉大。
方法内部转移及外部调用均重定位，未识别的布局/跳转直接拒绝；不使用 MD5 作为兼容输入。
这是目前已核验的指令布局，不能声称已支持任意编译布局。

### 检查与未完成范围

46 条针对性检查通过，包含原有分区模型回归、完整快照锚点解析及 Unicorn x86 执行：

- 六个 surface stub 在开、关和未知状态下执行，验证计算结果、栈、通用寄存器及分支标志位。
- 使用本机捕获的真实六处指令再次执行同样检查。
- 实际重定位后的 Init 遍历 961 个分块，写入五项边界/尺度参数，保持缓冲区末端哨兵与返回栈正确。
  清理函数在模拟器中替换为返回桩；该检查不覆盖游戏堆分配器或真实对象销毁。
- 变更 clamp 指令及重叠代码分配均被拒绝。

复现：为测试进程设置项目 `tmp/` 下的 TMP/TEMP；PYTHONPATH 包含 `probes/runtime`
以及安装 capstone/unicorn 的目录；`OPENSCP_RUNTIME_SNAPSHOT` 指向本机捕获的 metadata.json。
运行 `python -B -m unittest test_map_runtime_resolver test_map_runtime_snapshot test_map_runtime_surface
test_map_runtime_zoning test_zoning_grid_contract test_zoning_grid_routing test_zoning_grid_queries
test_zoning_polygon_raster test_zoning_raster_evidence`。
`audit_map_runtime_snapshot.py` 可重新校验快照并输出具体位置与重定位审计报告至项目 tmp。

**尚未完成：** DLL 加载/安装、活动地图身份与生命周期门控、线程安全挂接、分区 owner 路由、
销毁和临时地块早退清理、SCMOD 捆绑、实机地面/RCI/城市切换验收。
没有将这些原型注入游戏，没有替换 s2 包或写入游戏 EXE；不能把离线通过报告为游戏修复完成。
