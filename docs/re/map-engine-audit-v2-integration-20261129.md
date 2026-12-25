# Map/Engine Audit v2 接入记录

来源：`D:/ea-games/simcity_offline/entity/OpenSCP_Map_and_Engine_Audit_v2/OpenSCP_Map_and_Engine_Audit_v2`。已读四份报告及三个工具的相关实现；来源文件SHA-256账本在 `tmp/map-expansion-20261128/v2-source-hashes.json`。

> 以下为首次接入时的记录。当前修复、复核后的字节码位置及剩余验收见文末「勘误修复与验证」。

## 第一优先级：Zone 漏扩已复现并增加修复入口

使用本机原始 `tmp/citybox-unlock/edgewater-1031.bin` 与现有 `edgewater_expand_grid.py::expand` 重建旧候选，确认模拟图256²而全城Zone仍为128行、宽128。这是独立于cZoningGrid掩码失明的另一项缺陷，不能由地块索引修复替代。

新增 `region_zones.rs::repair_expanded_state` 与 `map_zone_repair` example。输入是已扩图、解压后的EGB；通过现有 `read_bootstrap_layout` 结构化定位PathSet后的Zone表，不搜索魔数。修复全城Zone，平移非空辅助Zone，保留局部bin和状态字段、前缀及Zone表后所有字节。缺全城Zone、原覆盖不完整、越界span、重复槽、截断或未知Zone版本均拒绝。重开结果确认前缀未改。旧实验脚本与已验证半海湾构建器不修改。

实包派生验证结果：

| 解压EGB | SHA-256 |
| --- | --- |
| 原始1031 | c9d7fe0e236300bebb2288e88bb7d727b8aa72961c59253f3424b36dedaf6e76 |
| 旧扩图重建 | cea24dd5e5312349bdacf11a4ebd66543b82e1f0ff28cb9183f24e78b2665487 |
| Zone修复件 | 898374196950a8f5fb593e220663956cc247b3d49631d9df4f02471cd75e5d3e |

修复件为9045194字节，Zone首末span为(0,0,256)/(255,0,256)，2470个全局bin保留。与v2工具从原始1031扩到256的输出逐字节一致。这里比较的是解压EGB字节，不是部署包或游戏行为。

```powershell
cargo run -p sc-properties --example map_zone_repair -- tmp/map-expansion-20261128/edgewater-v2-map-expanded.bin 128 tmp/map-expansion-20261128/edgewater-v2-zone-fixed.bin
cargo test -p sc-properties --lib
```

输出使用create_new，已存在则拒绝覆盖。新增测试覆盖256/512目标、非空辅助Zone平移、局部状态/后缀保留、截断与不完整全城Zone拒绝。库回归132通过、0失败、1项既有非地图actor资产测试忽略。

该入口只修复Zone，不扩模拟图，也不迁移存档的所有其它格索引消费者；因此不是任意旧存档扩容工具。当前测试修复件仍在tmp，不是生产构建或可部署地图包。

## 第二优先级：RT 与预编译shader

用v2只读工具读取实际安装的SimCity_App.package：

- `0469A3F7:40212015:00000002` 为35059字节，payload SHA-256 `0775f180d8b0d83e3b5861f6c68b58c4719e712e3e4fce9acd815dfa0b82d9a9`。17项RT记录与报告偏移一致；controlMap4Cpu/controlMapRT均512²，combinedEcoMapRT/combinedContourMapRT均128²。清单在 `tmp/map-expansion-20261128/v2-renderscript-audit.json`。
- `0469A3F7:40212004:00000002` 为6642242字节，payload SHA-256 `035809139022ad4ce9b023e7179c1e6659ab12dabd6de217546b5b9442c636cb`。偏移0x521033确为ps_3_0字节码头。具体寄存器用法及修改仍待逐指令复核，本轮未改shader。

下一步优先加入controlMap4Cpu.width/physicsFace的非零整除闸门、RT关联尺寸与mip一致性，以及指定shader的水平UV补丁白名单；保留垂直2048/-1024解码和建筑假内景/图集常量。共享RT/shader资源的城市环境隔离必须明确，不能直接全局替换尺寸后部署。

## 其它勘误与接入约束

| v2事项 | 当前处理 |
| --- | --- |
| 地块N−1布局、0xFC行步长、除法与句柄 | 与当前离线路由及已有252字节证据对齐；原生适配仍须覆盖拥有者析构，非仅七入口 |
| play_area负方向/区域原点/Y缩图 | 当前代码可见相应旧检查，待新增兼容入口并迁移调用方；本轮未动旧路径 |
| 静态单元矩阵、scale与局部Z | 待按实际资源和调用链验证，当前未修改 |
| 2D材质通道及合成矿层 | 待接真实资源发现/缺数据显式空层；当前未修改生产预览 |
| visible-size与零售Glide模型 | 待独立修复，保留开发版证据模型 |
| 架构文档过期结论与海平面TGI | 待逐处勘误 |
| 酒店、ControlNet及全局bin业务 | 按用户分工留给其它会话，当前不改行为实现 |

v2工具接入需要适配本仓库的已有格式支持：示例EGB解析器把map version 4的总和仍按32位读取，在本机 `edgewater-aligned-bootstrap.bin` 上会错位；仓库region_state已按64位读取，新增Zone入口复用它。v2地块模型也有按面积规范顶点方向的便携处理；当前开发版原函数模型保留有向半平面语义，两者可作交叉参考，但不直接替换为原生逐位验收器。

没有启动游戏、部署包或更改加载集合。游戏内RCI、正式地坪、重叠拦截、地表/水面及保存重载验收仍待完整地图链修复后由用户执行。

## 勘误修复与验证

- 嘉納谷 grid 脚本从原始压缩 1031 直接生成 SHA-256 `898374196950a8f5fb593e220663956cc247b3d49631d9df4f02471cd75e5d3e` 的解压 EGB。aligned 构建入口从固定哈希的历史候选重新生成含修复 Zone 的 v4 模拟图。
- 固定 App 资源哈希后，分别生成两个本地 DBPF 并逐资源回读。4096 候选包含 18 项，SHA-256 `4eb1bbd505a0d145e700640f1b32eba78d1f33c13c1cb58f70bcc157cb6064f3`。8192 包仅包含两项共享表面资源，SHA-256 `dd64482c7e7fa88cad2d7e64ce2775581da8aa46cd8725f27610aaffafa2a3f2`。输出留在 tmp/map-expansion-20261128。
- 4096 的 eco / physics / control 边长为 256 / 512 / 1024，整数采样步长为 2 和 2。8192 沿用半海湾 1024 物理面，三者为 512 / 1024 / 1024，步长为 2 和 1。独立解析输出的 17 个 RT，检查宽高、全部控制/深度 mip，并恢复尺寸字段后对拍原始字节。
- shader 库中的 0x520A6B 是实际 ps_3_0 起点。按 D3D9 注释长度跳过 DBUG 和 CTAB 后，def c1 在 0x5211B7，c1.x 在 0x5211BF。0x521033 落在 CTAB 的版本字段。分别对两个回读结果调用 D3DDisassemble，确认 `mad_pp r2.xy, r2, c1.x, c1.y` 标注为 topDownUV，c1.x 为 1/4096 与 1/8192，c3 保留 2、−1、1024、−2048。除该浮点字段外整库字节相同。
- 扩图检查覆盖四边、城市区域原点和 Y 缩图。超出当前生态格网的计划阻断；提供覆盖新范围的格网可通过。静态单元点与切线按三个连续轴和 scale 变换并保留局部 Z。零售 Glide 围绕各轴中点按 0.996 缩边；开发版独立保留固定常量模型。居中可见范围 4096–32768 米，步长 4096 米；不合法或缺失的原版字段继续回退全幅。
- 2D 正式渲染入口使用地下水、森林、土壤通道。草量按土壤与地下水的乘积开方估算。移除由地下水值猜出的道路标记。coal、ore、oil、waterTable、forest、soil 从已绑定的城市 EGB 栅格进入 PNG，缺少对应模板时返回空图层。用原版 RT0 和 EP1 渲染 D01FA985、B12DE348、BEAF0510、C04182E4，四者各返回六层，泰坦峡谷 desert=false。
- 这一对共享资源仍需要活动城市环境隔离。当前离线候选只覆盖已确认的延迟控制图 pass，其他材质变体、地块索引的原生适配、外圈正式地坪和 RCI、存档重载仍待验证。没有部署或启动游戏。

回归验证运行了完整 sc-properties 测试（库 137 通过，1 项既有忽略；其余测试组均通过）、29 项 zoning 探针、31 项地图前端测试和 3 项 i18n 审计。实际切换 zh-CN/en-US 后两种文案都显示当前边长和 4096 米步长。Cape Trinity 离线探针从两个静态单元生成 22 段曲线；未对其逐点做游戏内定位。无效的 8192/768 物理尺寸组合在写包前被拒绝。可复查字节回读记录位于 `tmp/map-expansion-20261128/surface-candidate-readback.json`。

## 第三批技术核验与贴花裁剪修复

第三批针对基准 3bf87808b3。本机以当前工作树、实际安装及零售 EXE 运行随包 verify_12_items.py，回执位于 tmp/map-v3-20261129/verification-current.json。#02–09 命中，#01、#10–12 检查旧缺陷，当前工作树已修复这些条件。四个 Rust 复现输入已按修复后的预期接入 crates/sc-properties/tests/map_audit_v3.rs 并通过，库测试 137 通过、1 项既有忽略。

上一轮仅修正 UV，延迟道路贴花仍以 ±1024 m 裁剪。按 #02 的 DBUG 输出复核本机解压 shader 库 035809139022ad4ce9b023e7179c1e6659ab12dabd6de217546b5b9442c636cb。v3 文档的库哈希以 3d565aca 开头；本次仅对本机已验证版本写出候选。将像素中心加法改读同值的 c1.y（0.5），腾出的 c2.x 保存水平半幅。裁剪加法改读 c2.x，保留 texkill。c3.z 继续给垂直高度解码供值。c1.w 仍用于输出 RGB。

4096 的完整候选包 SHA-256 为 81fa40a1884abc757d57e9d71b9a8089c314cafc53b125f1fd0bb37e7a913838，8192 的两项表面资源候选为 5e66fa82afd43c98cc46153be6da8756e1e945f0aaf14be5fdc66d18c95d53d8。两者分别写入 tmp/map-v3-20261129，DBPF 回读后独立反汇编，确认半幅分别为 2048 与 4096，UV 比例为边长倒数，垂直高度仍按 raw × 2048 − 1024 解码。恢复四个修改的 DWORD 后，整份 shader 库与原始字节一致。

#04 的离线插入模型在 (103,354) 重现旧夹取导致四个掩码全零，15×15 块布局恢复轴对齐与旋转样本；8192 的 (1200,0) 旋转样本在 31×31 布局恢复非零。原生索引实现、共享表面资源的城市环境隔离和游戏内验收仍待完成。

## 半海湾建筑地皮与 RCI 联测准备

半海湾 r5 区域资源与地皮表面候选配套使用。当前表面候选位于 `tmp/half-coast/combined/halfcoast-lot-surface.package`，SHA-256 为 `7d9c472c18ccb1455b101c078fba4d051ac9ce344951b43c2830a1ba0617aa6d`。通过 DBPF 写盘回读及独立 D3DDisassemble 核验，十个带 lotTextureSampler 或 overlayTextureSampler 的 pass 的地表坐标比例改为 1/8192。恢复十个 DWORD 后与上一版 shader 库逐字节一致，RT 资源与上一版完全一致。逐 pass 回执在同目录 lot-surface-readback.json。

使用 probes/runtime/half_coast_parcel_raster_replay.py 和 Unicorn 在隔离内存执行固定哈希 r2 中 AddOrUpdateParcel 的四边光栅运算。覆盖 7×7 与 31×31 布局的每个锚点，每点测试单独跨 X、单独跨 Y 和双轴旋转四边形。3030 个样本的四掩码与独立计算逐位相符，点选、选区及重叠模型均返回同一地块。该重放由测试设置锚点和记录，覆盖的是原生光栅运算；实际游戏的锚点选择、槽分配、释放及三种原生查询没有随之改变。旧布局嵌入宿主的 49 个块头仅占 1764 字节，新布局需 34596 字节。运行版必须为每个活动索引管理额外存储，并在重建和关闭时同步处理地块句柄。

本次没有部署。联合游戏验收仍需完成运行版索引接入及按城市隔离表面覆盖，再用备份后的半海湾新档验收地皮认领、重叠拦截、RCI 生长、基础设施和保存重载。
