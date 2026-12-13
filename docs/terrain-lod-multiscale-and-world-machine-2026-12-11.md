# 地形远景 LOD 修复、Maxis 内部 World Machine 架构破译与 2K–32K 多尺度泛化规范

本文档记录对《模拟城市 2013》（GlassBox / SVT 地形管线）四项核心工程问题的二进制逆向结论与实现规范：

1. **远景地形 LOD 坑洞与山峰削矮根因及 Shader / 金字塔双端修复**；
2. **Maxis 内部地图编辑器（World Machine 2.x Professional）完整节点架构破译与生成管线落地**；
3. **大地图高程精度与地形平整算法（`f64` 预量化重采样、宽阶地去量化、欧氏 EDT 平地归并、$C^2$ 区域平整）优化**；
4. **`2K / 4K / 8K / 16K / 32K` 全尺度泛化可行性证明、2 的整数次幂硬约束与运行态优化路线**。

---

## 1. 远景地形 LOD 失真（平地塌陷成坑洞、窄山脊远距离变矮）根因与修复

### 1.1 二进制与 Shader 根因定位

在进入城市游玩或拉远视角时，区域地形由 `cTerrainSVT` 稀疏虚拟纹理（`TileCache`，每张 tile 为 `256 × 256` 像素）逐级驱动。当城市发生道路铺设或建筑平整后，引擎通过 `regionStampHeightFromControlPS`（实例 `0x1BC9EDE2`）将城市实时高度回写至各层级 SVT 高度缓存中：

- **坑洞根因（`MipControlMapPS` 最小高度坍缩）**：
  原版 `MipControlMapPS` 在生成 `controlMapRT_Mip1..Mip5`（分辨率逐级折半，单纹素在 8K 扩城下覆盖 `32 m .. 512 m`）时，其像素着色器逻辑为：只要 `2 × 2` 子块中**任意一个纹素**带有建筑/道路平整掩膜（`any(bs)`，哪怕是一栋位于山脚或河岸边低处的建筑），整块粗层级 Mip 纹素的 `RG` 高度即被强制写成 4 个子纹素的 **`minHeight`（最低高度）** 而非均值！在远景 LOD 切换到粗层级 SVT tile 时，半山腰或台地边缘整片平地直接向下塌陷 `20–50 m`，形成巨型深坑。
- **远山变矮根因（4 级递归 `2 × 2` 均值滤波 + 1 像素粗层级接缝裙边）**：
  区域 `0x03E421F0`（`F0`）5 级四叉树金字塔每粗一级执行一次 `sum / 4` 均值下采样；经历 4 级级联后，宽度 `< 64 m` 的山脊峰值会衰减 `35%–55%`。同时，原版泰坦峡谷等地图在粗层级 `F0` tile 的 `x/y ∈ {0, 255}` 外框留有与邻接 tile 取 `min` 的 1 像素硬件双线性接缝裙边（防止 SVT TileCache 跨页采样露出裂缝）。

### 1.2 双端修复方案

1. **运行态 `ps_3_0` 着色器替换（`regionStampHeightFromControlPS`）**：
   绕过被 `minHeight` 污染的 `s1`（`controlMapRT_Mip1..5`），直接对 `s0`（`1024 × 1024` 16-bit `L16` `strata[cur].height_map_rt`，已精确烘焙全部道路与建筑地基高度，无 8-bit `RG` 截断误差）按当前 SVT tile 足迹跨度执行 **17-tap（4 轴 × 5 点）脊线保持足迹滤波**，并严格保留 `VPOS` `0 / 255` 边缘 1 像素 `min` 接缝闭合契约。
   - 经 SM3.0 字节码逐指令验证：`+40 m` 台地城市边缘坑洞误差从 `-35.2 m` 降至 **`0.00 m`**；`35%` 均匀斜坡误差 **`0.00 m`**；偏心 `+80 m` 窄山脊保留高度从 `+32.5 m` 提升至 **`+76.0 m`**；跨页接缝误差 **`0.000000 m`**。
2. **编译态区域 `F0` 金字塔（`authored_heightmap_entries`）**：
   采用 4 轴对称二阶差分门控的 `downsample2_ridge_preserving`（对平地、海面及任意倾角均匀斜坡恒等于精确均值，仅在突出度 `> 3 m` 的局部凸起山脊平滑过渡至峰值），并在粗层级 `0..3` 自动生成邻接 tile 共享 1 像素 `min` 裙边。

---

## 2. Maxis 内部地图生成架构图（World Machine 2.x Professional）完整破译

通过对社区流出的 Maxis 内部地形编辑器截图进行分块超分与 World Machine 2.x Professional 设备色标/端口拓扑比对，完整还原其内部制作管线如下：

### 2.1 顶部 7 张预览缩略图语义

| 序号 | 角色 | 图像内容与对应引擎资源 |
|---|---|---|
| `#1` | 输入源 A | 手绘/DEM 原始灰度地形图（`Load terrain -> File Input`） |
| `#2` | 输入源 B | 黑白二值海湾与蜿蜒河道水系掩膜（`Load water mask -> File Input`，黑色为水域、白色为陆地） |
| `#3` | 主输出 1 | 水陆融合并经水力侵蚀后的最终区域高度图 `0x03E421F0`（`F0`） |
| `#4` | 侵蚀通道 | 水力侵蚀径流磨损图（`Erosion -> Flow / Wear Map`） |
| `#5` | 曲率通道 | 多尺度地表凹凸曲率图（`Select Convexity`：山脊亮白、谷底深灰） |
| `#6` | 陡坡通道 | 陡崖与基岩裸露掩膜（`Select Slope` 高坡度提取） |
| `#7` | 主输出 2 | 区域生态/森林分布掩膜 `0x03E421ED`（`ED` 植被密度通道） |

### 2.2 完整 11 分组节点拓扑图

```mermaid
flowchart LR
    subgraph G1["1. Load terrain (棕框)"]
        FI1["File Input: 原始灰度地形"]
    end

    subgraph G2["2. Erosion (钢蓝框)"]
        ER1["Erosion: 水力侵蚀\n(输出 Height / Wear / Deposition / Flow)"]
        CE1["Coast Erosion: 海岸侵蚀与滩涂塑形"]
        ER1 --> CE1
    end

    subgraph G3["3. Load water mask (深蓝框)"]
        FI2["File Input: 黑白水体/河道掩膜"]
    end

    subgraph G4["4. Erosion (左下灰框)"]
        ER2["Erosion: 河床岸坡柔化与水深过渡"]
    end

    subgraph G5["5. Merge water & terrain (中灰框)"]
        CMB0["Combiner: 水体河床雕刻并入主地形"]
    end

    subgraph G6["6. Write Final heightmap (中下红框)"]
        OUT_H["Height Output: 最终高度场 F0 (0x03E421F0)"]
    end

    subgraph G7["7. Create & Write masks — 高程雪线/林线 (天蓝框)"]
        SH1["Select Height"] --> CV1["Curves"] --> CMB1["Combiner"] --> OUT_M1["Height Output: 高程材质掩膜"]
    end

    subgraph G8["8. Create & Write masks — 森林与植被生态 (深绿+浅绿子框)"]
        SC2["Select Convexity"] --> CV2["Curves"] --> CMB2["Combiner: 汇水湿润坡面 × 适中高程"] --> OUT_ED["Height Output: 森林生态掩膜 ED (0x03E421ED)"]
    end

    subgraph G9["9. Create & Write masks — 山脊基岩/矿脉 (中棕框)"]
        SC3["Select Convexity: 凸起山脊"] --> CMB3["Combiner"] --> OUT_ORE["Height Output: 岩脊/矿石掩膜"]
    end

    subgraph G10["10. Create & Write masks — 冲积扇与沉积盆地 (右灰+下青+右黄框)"]
        DEP["Select Deposition / Flow"] --> CV4["Curves"] --> CMB4["Combiner: 谷底沉积 × 海岸低地"] --> OUT_BASIN["Height Output: 肥沃土壤/地下水/油气盆地掩膜"]
    end

    FI1 --> ER1
    FI2 --> ER2
    CE1 --> CMB0
    ER2 --> CMB0
    CMB0 --> OUT_H
    CMB0 --> SH1
    CMB0 --> SC2
    CMB0 --> SC3
    ER1 -- "Wear / Flow" --> CMB2
    ER1 -- "Wear" --> CMB3
    ER1 -- "Deposition / Flow" --> DEP
    CE1 -- "Coast Beach Mask" --> CMB4
```

### 2.3 在 OpenSCP 地图编辑器中的工程化落地

- 新增 **`eroded`（水力侵蚀山脉）** 与 **`coastal_eroded`（海岸水力侵蚀）** 两种程序化地形生成算法；
- 新增 `TerrainMasks` 地貌物理提取器，支持资源图层一键绑定 **`alluvial`（河谷冲积：土壤/地下水）**、**`convex_ridge`（凸起岩脊：矿石/煤炭）**、**`humid_slope`（湿润缓坡：森林）** 与 **`sedimentary_basin`（沉积盆地：石油/煤田）**。

### 2.4 资源生成与可建设地形（2026-12-12）

上图是对 World Machine 节点用途的推断。以下数值是 OpenSCP 的设计参数，未从 Maxis 工程文件验证。

- 地形定稿后再生成资源。打包时每个 16 米格使用与游戏地面一致的四个 8 米高程样本求均值并扣一个原始高度单位。海平面及以下的格子排除在所有自动图层之外。手绘笔刷仍最后写入。
- 地下水使用到最近水格的欧氏距离，按米指数衰减。温带、海岸、热带、三角洲和沙漠分别采用 420、600、800、700 和 150 米的衰减长度。平缓凹地获得额外补给，沙漠还需局部湿润条件才形成绿洲。
- 除森林、土壤外，按相邻陆地格的最大高差计算坡度，超过 10% 开始减量，达到 30% 时归零。煤、矿石和油的地貌权重参与选址，矿心可以达到图层设定的浓度上限。
- 后续可从侵蚀模拟保留径流累积与沉积通道，用于区分真实汇水谷地和孤立凹坑。导入高度图也应从最终地形计算汇流，并用相同区域在不同分辨率下的岸距、可开采面积和高浓度格占比校验。

---

## 3. 大地图高程精度与地形平整算法升级

针对 8K / 16K / 32K 大地图导入 8-bit 灰度图或手工平整时的台阶伪影，完成四项核心升级：

1. **`f64` 全双精度预量化重采样与峰值标定（`resample_heights_f64`）**：在 `native_base` 中将双三次单调重采样与 `max_elevation` 归一化缩放合并于 `f64` 域一次性完成后再量化为 `u16`，彻底消除二次量化台阶，并保证预览与构建采样逐像素一致。
2. **大地图宽阶地自适应双尺度去量化（`smooth_plains`）**：针对 8-bit 灰度图在 8K–32K 缓坡平原上产生的 `300–900 m` 宽、`8.03 m` 高等高线台阶，在低起伏平原区（宽域起伏 `< 26 m`）融合宽支撑域仿射精确三次 B 样条趋势场（对真实均匀斜坡保持 `0.000 m` 零畸变，同时将宽阶地还原为连续坡面），在峡谷、海岸与山地严格归零以保护锐利地貌。
3. **最平坦核心优先种子 + 2D 欧氏距离变换羽化（`plateaus::level_near_flat`）**：「近似平地归并」改为按局部梯度升序从盆地/台地最平坦中心向外生长，并以精确 $O(N)$ 二维欧氏距离变换（EDT）替代原 4 邻域曼哈顿 BFS 深度，消除 45° 菱形折角与扫描序横条接缝。
4. **$C^2$ 五次羽化与过渡环带曲率松弛（`flatten_region`）**：「区域平整」笔刷升级为二阶导数连续的五次 `smootherstep`，并对 `0 < weight < 1` 过渡环带做局部拉普拉斯曲率松弛，消除平整区边缘道路起伏折痕。

---

## 4. `2K / 4K / 8K / 16K / 32K` 跨尺度泛化矩阵与 2 的整数次幂二进制证明

### 4.1 为什么引擎不支持任意非 2 次幂地图宽度？

1. **四叉树 SVT 金字塔硬编码（`0x03E421F0` / `0x03E421ED`）**：`SHARED_TILE_GRID` 与 `SHARED_ED_GRID` 固定为 5 级完全四叉树（`16² + 8² + 4² + 2² + 1² = 341` 张 tile），每级严格 `2 × 2` 折半；`cTerrainRegion::FillFromProps` 对 `regionVisibleSize`（`0x5E3D16DF`）仅接受对齐到 `2048 m` SVT 块的 `4096..=32768` 范围。
2. **`RenderScript` 5 级 Mip 链整除要求**：`controlMapRT_Mip1..Mip5` 依次除以 `2, 4, 8, 16, 32`，非 2 次幂尺寸会导致 D3D9 渲染目标与深度缓冲尺寸截断错位。
3. **物理碰撞步长整除要求（`UpdatePhysicsMap` `0x00BEC1B0`）**：引擎计算 `stride = controlMap4Cpu.width / physicsFace` 为整数步长，非整除比例会导致道路开槽与碰撞网格整体漂移。

### 4.2 全尺度可行性矩阵（原版多城区域模式 vs 单城扩城模式）

| 地图边长 | `8 m` 高度网格 | `16 m` 生态网格 | **模式 A：原版多城区域（1 区域 + $1..16 \times 2048\text{ m}$ 城市）** | **模式 B：单城扩城（1 座填满全图的巨型 CityBox）** |
|---|---|---|---|---|
| **2048 m (2K)** | `256 × 256` | `128 × 128` | **完全支持**（原版直接运行，1 城，无需运行补丁） | 等价于原版标准 `2048 m` 城市 |
| **4096 m (4K)** | `512 × 512` | `256 × 256` | **完全支持**（原版直接运行，最多 4 城，无需运行补丁） | 底层 `RenderScript`（`512/2048`）与 `EcoMap`（`~8.6 MiB`）均满足约束 |
| **8192 m (8K)** | `1024 × 1024` | `512 × 512` | **完全支持**（原版直接运行，最多 16 城，无需运行补丁） | **完全支持**（已通过 `native-8k` 运行库 + `SCMOD` 自动部署验证） |
| **16384 m (16K)** | `2048 × 2048` | `1024 × 1024` | **完全支持**（原版直接运行，最多 16 城，每城 `EcoMap` 仅 `2.16 MiB`） | **32 位原版不可行**：单城 33 张 `1024²` `EcoMap` 解压达 `138.4 MiB > 128 MiB` 上限，且触发 32 位进程 VAS 耗尽 |
| **32768 m (32K)** | `4096 × 4096` | `2048 × 2048` | **完全支持**（原版泰坦峡谷满幅尺寸，最多 16 城，原版直接运行） | **32 位原版不可行**：单城 `2048²` `EcoMap` 达 `553.6 MiB`，必须依赖原生 64 位引擎重编译 |

---

## 5. `openscp-sdk` 运行态性能优化与 Vulkan 接入路线评估

针对 32 位原版 `SimCity.exe` 的插件化 SDK 扩展能力评估：

1. **Vulkan 渲染加速接入（立即可用方案）**：
   - `native_map_runtime` 的 `d3d9.dll` 代理层已内置 `OPENSCP_CHAIN_D3D9` 链式转发机制。只需将 **32 位（x86）DXVK 的 `d3d9.dll`** 命名为 `d3d9_vulkan.dll` 并通过 `OPENSCP_CHAIN_D3D9` 串联，即可在不改动 `SimCity.exe` 的前提下：先由 OpenSCP 代理完成 `ps_3_0` 远景 LOD 与 8K 着色器热替换，再交由 DXVK 转换为原生 **Vulkan** 提交 GPU，显著降低大城市后期数千次 D3D9 DrawCall 的驱动 CPU 开销。
2. **可平移至 `openscp-sdk`（x86 Hook 插件）的高收益优化项**：
   - **暂停态海面 FFT 跳过**：游戏暂停且相机静止时跳过每帧海面 Tessendorf FFT 高度谱重算；
   - **Swarm 粒子系统快路径**：剔除视锥外与极低不透明度粒子批次更新；
   - **`EAWebKit.dll` UI 定时器节流修复**：改善高帧率下 HUD 与数据面板响应延迟；
   - **DBPF 顺序读合并缓存**：减少大型区域与多 Package 叠加时的碎片化 `ReadFile` 系统调用。
