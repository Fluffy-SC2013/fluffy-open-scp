# 2026-12-02 8192 米自制地图道路放置崩溃、台阶状路痕与斑点状钻穿取证及修复

针对 8192 米旧金山测试包（`77e123fc277b261a…`，714 条 DBPF 资源，海平面 `-200.0 m`，F0 高程 `[-223.93 m, +120.02 m]`）在实机测试中出现的两类问题：

1. 放置道路可能触发崩溃；
2. 放置道路在地面留下台阶状痕迹，部分位置出现斑点状地形钻穿路面，且预先对地图执行平整操作仍无法消除。

本文基于零售版 `SimCity.exe` 机器码反汇编、`SimCity_App.package` 中 `0x0469A3F7` 渲染脚本与预编译 D3D9 像素着色器库反汇编，以及测试包 EGB / F0 逐字节解包给出完整因果链与工程修复。

---

## 1. 问题一：放置道路可能触发崩溃的三项根因

### 1.1 地图包缺失 `0x0469A3F7` 渲染脚本导致物理高度回读步长为零

玩家释放鼠标提交道路（`cToolPathPlacer` `0x007CDF10` / `0x007E1A77`）后第 2 帧置位 `mPhysicsMapDirty = 1`，经 D3D 事件查询（`0x00BF1030`）与工作线程锁表（`0x00BEC6D0`，锁定 `controlMap4Cpu` `0x1E53E618`）回到主线程 `0x00642A50`，依次调用 `UpdatePhysicsMap`（`0x00BEC1B0`）与 Bullet 碰撞高度场重建 `SCBvhHeightField::Update`（`0x0077E940`）。

`0x00BEC1B0` 入口处执行两次 `idiv` 计算块尺寸与控制图采样步长：

- `edi = physicsFace / ecoSide`（`0x00BEC1D5`）；
- `ebp = controlMap4Cpu.width / physicsFace`（`0x00BEC1F2`）。

测试包内未打包任何 `0x0469A3F7` 资源（此前 `crates/sc-map/src/runtime_targets.rs` 未接入 `mod_flow_map_recipe.rs::build_draft`），运行时仍回退到原版 `512×512` 的 `controlMap4Cpu`。在 `physicsFace = 1024` 的 8192 米可执行文件上，`ebp = 512 / 1024 = 0`，回读循环（`0x00BEC2BA..0x00BEC2D5`）对脏块内所有物理格恒定读取 `(0, 0)` 角点像素（海底 `-200..-224 m`），瞬间将道路下方的 CPU 物理高度图与 Bullet BVH 写成百米级垂直断崖与退化三角形。

### 1.2 水路与岸线未抽稀且 `0x04F90CCD` 停靠路径埋入可建陆地地下

`src-tauri/src/mod_flow_map_ground_routes.rs` 对启用平滑的路线统一执行约 `8 m` 步长的三次样条重采样，但仅对 `highway` 与 `rail` 执行弦长抽稀。测试包城市 EGB 的 `EcoPathSet v6` 膨胀至 **1906 段**，其中水路/岸线占 **1777 段**：

- `path[4]`（主航道 `0xF2C46AA3`）：884 段，弦长 `7.09..8.92 m`；
- `path[5]`（岸线停靠路径 `0x04F90CCD`）：438 段，最短弦长仅 **`1.36 m`**，`max_tan / chord = 2.60`（三次 Bézier 切线折叠），且 **862 / 876（98.4%）个端点位于干陆地**（地形高程最高 `-179.2 m`，高于海平面 `20.8 m`）；
- `path[7]`（岸线停靠路径 `0x04F90CCD`）：453 段，弦长 `2.99..9.44 m`，**323 / 906 个端点穿过旧金山城区可建平地**（`x = 542..2280, y = -1124..1458`），以 `z = -193.0 m` 埋在地面以下 `7..14 m`。

`0x04F90CCD` 属于带路旁 `cParcel` 的岸线停靠路径，载入时向 `cZoningGrid` 批量注册地块并参与 `cToolPathPlacer` 的路径相交、吸附与切分查询。玩家在城区陆地绘制普通街道跨越这批 `1.36..2.99 m` 的地下微段时，极易触发亚路宽退化样条切分与地块重叠异常。

### 1.3 合成区域边缘标记单位 `0x22DD0345` 缺少旋转矩阵且与公路入口零距离重合

反汇编 `cGraphicsGame::PathCreate`（`0x0068D936..0x0068DA2A` → `0x0051D4B0`）表明：原生创建区域边缘标记 `0x22DD0345` 时固定写入 `flags = 0x06`（`HAS_ROTATION | HAS_POSITION`）及沿道路切线正交归一化的 3×3 旋转矩阵，使其非模拟属性 `0x00FBA610 = (18, 0, 0)` 将 `16×16×64 m` 碰撞盒（`0x00F9EFBA`）偏置到道路法向一侧 `18 m`。

而测试包从无旋转全局控制器 `0xE9708DA6`（`flags = 0x08`）克隆出 `flags = 0x0C`（缺少 `flags & 2` 旋转矩阵），并将 `slot 12` 放在距边界 `64.0 m` 处 `(4036.27, 2448.60, -155.83)`——与 `slot 8`（`Road Portal` `0xA70FD2CA`）**平面距离 `0.00 m` 完全重合**，且单位矩阵将 `+18 m X` 碰撞盒直接投到东西向高速中心线上 `(4054.27, 2448.60)`。

---

## 2. 问题二：台阶状痕迹与斑点状钻穿的着色器根因（与地形平整无关）

对 `SimCity_App.package` 中 `0x0469A3F7:0x40212004` 与 `0x40212005` 反汇编得到完整地表整地管线：

1. **`copyHeightMapToRG`（`PS 0x5A8C6D`）**：将 `currentHeightMap`（`1024²`，8192 米下 `8 m/格`）编码进 `D3DFMT_A8R8G8B8` 的 `controlMapRT`：
   - 粗字节 `R = floor(h * 255) / 255`（每级 `2048 / 255 = 8.03137 m`）；
   - 细字节 `G = floor(frac(h * 255) * 255) / 255`（每级 `0.0315 m`，每跨越 `8.03137 m` 发生一次 `255 <-> 0` 锯齿回绕）；
   - 路基下沉掩码 `B = 0`。
2. **`pathsTopDown` / `roadMaskPS`（`PS 0x58951E`、`0x589C43`）**：将道路高程减去 `0.10 m`（`c2.y = -4.88281257e-5`）后按同样规则写入 `RG`，并在道路走廊内写入 `B = 1.0 - adjustment`（核心区 `B = 1.0`）。
3. **`copyControlMapToHeightMap`（`PS 0x5A9029`，通道 `bindCurrentHeightMapAsTarget`）**：以 **`D3DTEXF_LINEAR`（`min=2, mag=2, mip=2`）** 采样 `s14`（`controlMap`），执行 `(R + G / 255.0) - B * (0.5 / 2048.0)`（核心区再下压 `0.50 m`，合计将路面下方地形压低 `-0.60 m` 以防地形网格穿出 3D 路面）。

即使玩家事先将地形完全推平，上述管线在 8192 米地图上仍必然产生两类伪影：

1. **`512×512` 控制纹理欠采样导致的 `16 m` 台阶状痕迹与对角漏采钻穿**：
   原版 `controlMapRT` 仅 `512²`，在 8192 米地图上单像素高达 **`16 m × 16 m`**（原版 2048 米城市为 `4 m × 4 m`）。`16–24 m` 宽的普通街道在斜向绘制时仅约 `1` 像素宽：命中的控制图像素在地面压出 `16 m × 16 m` 轴对齐方形 `-0.60 m` 凹坑，突出路缘外侧形成明显**台阶状痕迹**；相邻未命中的对角像素保持 `B = 0`（未下压），回写 `1024²` 高度图后高出已下压区 `0.60 m`，周期性顶穿路面。
2. **`A8R8G8B8` 硬件 `D3DTEXF_LINEAR` 独立插值 `R`/`G` 导致的 `8.031 m` 回绕尖峰（斑点状钻穿）**：
   每当平坦台地的高程落在任意粗字节边界 `z_K = -1024 + K * (2048 / 255)` 上方 `0.10 m` 内（旧金山 `[-200 m, +120 m]` 区间内每隔 `8.031 m` 出现一次，如 `-196.77, -188.74, -180.71, -172.67 m…`），路外平地像素编码为 `(R = K, G = 0..3)`，而减去 `0.10 m` 偏置的路面像素跨界回绕为 `(R = K - 1, G = 251..254)`。GPU 对 `UNORM8` 纹理执行硬件线性过滤时在 8 位定点下分别插值并舍入 `R` 与 `G`，实测在 `z = -188.707 m` 平地上产生 **`+2.742 m`** 的伪高程尖峰，直接刺穿路面形成斑点状钻穿。（原版 `MipControlMapPS` `0x5A9B62` 专门改用 4 点采样先解码 `float32` 再合并以避免该硬件缺陷，但 `copyControlMapToHeightMap` 遗漏了该处理。）
3. **编辑器 `level` 画笔与烘焙海岸余量缺口**：
   `mod_flow_map_editor_terrain.rs` 中 `level` 画笔在 `r = radius` 处无径向羽化，易留下环形台阶；同时 `bake_height_strokes` 与 `apply_coastal_freeboard` 互相假设对方处理 `"baked"` 模式，导致保存平整笔刷后的低洼海岸带在构建时漏掉 `+4.45 m` 海岸余量抬升。

---

## 3. 修复方案

1. **自包含 `0x0469A3F7` 渲染脚本与着色器补丁（`crates/sc-map/src/runtime_targets.rs`、`src-tauri/src/mod_flow_map_recipe.rs`）**：
   - 在 `build_draft` 构建 `4096 m` / `8192 m` 地图包时自动注入 `0x0469A3F7:0x40212005:0..3`、`0x40212015:0..3` 与 `0x40212004:0..3` 共 12 条资源（未改动的默认半水湾配方 `half_coast::build` 保持 `GOLDEN_SHA256` 逐字节不变）；
   - 将 `controlMapRT`、`controlMapRT2`、`controlMapDepth`、`controlMap4Cpu` 统一升至 **`2048×2048`**（8192 米下恢复原版 **`4 m/像素`** 精度，且同时整除 `256`、`512`、`1024` 三种物理网格尺寸，`ebp = 8 / 4 / 2` 恒为正整数），同步缩放各级显式 Mip RT 与 `combinedEcoMapRT` / `combinedContourMapRT`；
   - 将 `bindCurrentHeightMapAsTarget` 的 `s14` 采样器由 `D3DTEXF_LINEAR` 改为 **`D3DTEXF_POINT`**，并在原 `740` 字节像素缓存槽位内原位替换 `copyControlMapToHeightMap` 为 `ps_3_0` 4 邻域 `float32` `dp3` 解码 + `(1 + 7*B)` 道路权重双线性插值着色器（保留原 `148` 字节 `CTAB` 与容器偏移不变），彻底消除 `8.031 m` 粗字节回绕尖峰与切方路缘钻穿；
   - 同步修补全部 4 个画质档位的 `controlDecalPS`（`1 / city_meters` UV 与 `city_meters / 2` 裁切半幅）及 12 处地块/选择框水平 `heightMapUV` / `topDownUV` 常量，同时兼容两个零售版 `SimCity_App.package` 修订。
2. **水路/岸线抽稀与干陆地岸线外推（`src-tauri/src/mod_flow_map_ground_routes.rs`）**：
   - 对平滑后的 `shipping`、`shore` 及长距离 `road` 执行保端点与曲率的三维折线抽稀；
   - 构建阶段自动将误画在干陆地上的 `shore`（`0x04F90CCD`）顶点外推至最近湿水体岸线外侧并重抽稀，旧金山测试包总段数由 `1906` 降至 `245`，`0x04F90CCD` 干陆地顶点数由 `591` 降至 `0`。
3. **边缘标记 `0x22DD0345` 正交切向旋转与入口分离（`crates/sc-properties/src/region_state/authoring.rs`、`src-tauri/src/mod_flow_map_editor_terrain.rs`）**：
   - 为 `0x22DD0345` 写入 `flags | 2 | 4` 与沿高速外向切线构造的正交旋转矩阵（`det = +1`），使其 `+18 m` 碰撞盒严格落在高速法向路侧；
   - 将边缘标记内缩距离调整为 `80 m`（仍在 `204.8 m` 边缘判定带与 `100 m` 去重半径内，且与 `64 m` 处的 `Road Portal` 保持 `16 m` 净距）。
4. **`level` 画笔外圈平滑羽化与烘焙海岸余量恢复（`src-tauri/src/mod_flow_map_editor_terrain.rs`）**：
   - `level` 画笔保留内圈 `60%` 完全齐平，外圈 `40%` 采用 `smootherstep` 平滑过渡；
   - 移除 `apply_coastal_freeboard` 对 `"baked"` 模式的提前跳过，确保平整保存后的低洼海岸在构建包时正常获得防切穿余量。

---

## 4. 本地验证结果

- 旧金山测试包回放对拍：平坦台地跨 `z = -188.737 m` 粗字节边界斜向铺路时，路面下高度由修复前的 **`+2.742 m`（刺穿路面）** 变为 **`-0.624 m`（稳定位于路面以下）**；`EcoPathSet` 总段数 `1906 -> 245`，干陆地地下 `0x04F90CCD` 段数清零。
- 自动化测试套件：`cargo test -p sc-map`（含 `GOLDEN_SHA256 = b4006bba…` 金样本一致性与 12 条零售 `0x0469A3F7` 补丁校验）、`cargo test -p sc-properties --lib`、`cargo test --manifest-path src-tauri/Cargo.toml --lib mod_flow::map_`、`npx vue-tsc --noEmit`、`npx vitest run` 全部通过。
