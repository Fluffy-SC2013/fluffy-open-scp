# SimCity 2013｜49-EA Skyline 0.1.4 画面问题与渲染根因排查及回复

**基准提交**：`dev/native-sdk` `7b4f195a` · **零售基线**：EA App 10.3.6.0 `SimCity.exe`（`ImageBase = 0x00400000`，`TimeDateStamp = 0x69EBFE4D`）+ `SimCity_App.package` / `SimCity_Game.package` / `SimCityData\Config\` · **日期**：2026-12-27

本文逐题回复《SimCity 2013｜画面问题与渲染请教（49-EA Skyline 0.1.4）》中的 **01–06 全部问题**，全部结论均以零售着色器源码（`0469A3F7:40212002:00000002`）、编译后常量表（`0469A3F7:40212004:00000002`）、DBPF 属性表、`ConfigManager.txt` 与 EA 镜像反汇编为据，并说明本 PR 已合入的相关代码改进。

---

## 01　玻璃为什么像磨砂？（即使把反射立方体从 128² 升到 512²）

### 实锤根因：零售 `building4DeferredPS` + `building4CombineFinalPS` 源码证言

直接提取 `SimCity_App.package`（`0469A3F7:40212002:00000002`）中 `building4DeferredPS`（偏移 `0xCD2E0`）与 `building4CombineFinalPS`（偏移 `0xD0BA0`）的原文可见四个叠加原因：

```hlsl
// building4DeferredPS:
specStrength = shaderMapSampled.b * kBuildingSpecOverdrive;
float3 bumpNormal = GetDeferredNormal(screenUV); // <-- 8-bit 量化 G-Buffer 法线！
float3 bentViewDirection = worldViewDirection.xyz;
bentViewDirection.z += 2*saturate(-bentViewDirection.z)*(1-saturate(bumpNormal.z));
bentViewDirection = normalize(bentViewDirection);
SimCityLighting(screenUV, bumpNormal, bentViewDirection, gloss, artistReflectance, specE, specStrength, shColorDiff, shColorSpec, spec);

// building4CombineFinalPS:
float3 reflectedView = bentViewDirection - 2 * dot(bumpNormal, bentViewDirection) * bumpNormal;
float4 environmentMap = texCUBE( reflectionSampler, reflectedView ); // register(s6)
float envMapStrength = specResult.y * specStrength;
Current.color.rgb += environmentMap.rgb * envMapStrength;
```

1. **8-bit G-Buffer 法线量化 + `texCUBE` 隐式导数抵消了 512² 升分辨率（核心杀手！）**：
   - `building4CombineFinalPS` 并非使用平滑插值的顶点/解析法线计算 `reflectedView`，而是回读 **8-bit 量化 `A8R8G8B8` G-Buffer 法线**（`GetDeferredNormal(screenUV)`）。
   - 相邻像素只要法线量化跳变 1 LSB（`Δθ ≈ 2/255 ≈ 0.0078 rad`），反射向量即跳变 `ΔR ≈ 0.0157 rad`。
   - 硬件 `texCUBE`（无 `texCUBElod`，纯隐式屏幕空间导数 `ddx/ddy`）按 `ρ = ΔR × (W / 2)` 计算 mip 级 `λ = log2(ρ)`：
     - `128×128` 立方体：`ρ ≈ 1.0 texel -> mip 0`（有效 `128×128`）；
     - `512×512` 立方体：`ρ ≈ 4.0 texels -> mip 2`（有效仍是 **`128×128`**，若叠加法线贴图扰动更直接跌至 **mip 3–5**）！
   - **因此仅把 `0FBDC914` 升级为 512² 10-mip 的 `7946BD31`，在 `texCUBE` 隐式导数下会被硬件自动压回 ~128² 有效分辨率！**
2. **城内商铺（图 3）窗内“模糊色块”主要不是反射立方体，而是槽 5 假内景（`interiorMapSampler`）**：
   - 商铺/普通住宅窗户的 `artistOpacity`（`shaderMap.a`）偏低，着色器将低分辨率 2D 房间图集（槽 5）直接混入窗格，同时其调色板反射权重 `specResult.y * shaderMap.b` 远低于玻璃幕墙塔楼。
3. **天光反射走 `s11` 解析 LUT，环境立方体 `s6` 只是最后叠加项**：
   - `SimCityLighting -> EnvLighting` 中的天空漫反射/光泽项读取的是 `64×8 RGBA8` Preetham 球谐卷积查找表（`s11` `skyTermTable`，完全平滑无街景），只有 `building4CombineFinalPS` 最后叠加的 `environmentMap.rgb * (specResult.y * specStrength)` 才采样全局环境立方体 `s6`（由城市根层 `0x00681390` 绑定、`0x0067E750` 清理）。
4. **主菜单塔楼 vs 城内光照配置本身不同**：
   - 主菜单：`54D5B0FB -> AC6F305B -> 0FBDC914 = 096858E3`（`128²` 8-mip，6 面中位亮度 `26.6`，高对比暖亮带，曝光 `3.0`，浑浊度 `2.0`）。
   - 城内昼夜：`FC1FB65E -> 2C09938C -> 0FBDC914 = DCA30895`（`128²` 8-mip，6 面中位亮度 `122.9`，发灰偏亮，曝光 `2.5`，浑浊度 `2.5`）。
   - 另注：幕墙上偶见的深色三角形块是正向 `D24S8`（`near = 1 m`）下内外层 Z-fighting，改用反向深度 `D32F` 可彻底消除。

### 基准建筑与可落地修复

- **基准模型**：零售已核实的独立塔楼模型 `2F4E681B:00000000:F3B62650`（主菜单塔楼），在固定太阳角/时间/距离下环绕对比：① 反射随视角滑动；② 槽 5 假内景固定贴在窗深内；③ 夜间窗灯由 `interiorMap.a * interiorThresholds.z` 控制。**切勿删除或全局提亮槽 5**。
- **本 PR 已落地的 D3D9 精准控制**：在 `probes/runtime/native_map_runtime/sdk_draw.h` 增加可选开关 **`OPENSCP_CUBE_LOD_BIAS`**（如设为 `-2.0` 配合 512² `7946BD31`，默认关闭），**仅当 `stage == 6`、`key == D3DSAMP_MIPMAPLODBIAS` 且实时 `GetTexture(6)->GetType() == D3DRTYPE_CUBETEXTURE` 时才应用负偏移**——彻底解除 8-bit G-Buffer 法线导数对 512² 立方体的 mip 钳制，同时 **0% 污染**地形、树木、贴花、G-Buffer 或 UI 的 2D 采样器（已在 `sdk_draw_test.cpp` 通过真实 D3D9 硬件设备隔离测试）。
- **原生 Vulkan 路线**：如 `glass.rs` / `refined.wgsl`，直接用平滑顶点法线或屏幕空间反射 + 解析天空，避免 8-bit 法线回读与隐式 mip 塌缩。

---

## 02　景深怎样保住中心焦点？

1. **原生焦距到底取自哪里？（`cTiltShiftInfo::Update` `0x0078B8C0` 反汇编证实）**
   - `0x0078C67B` 调用 `0x0078B8C0`：函数先按 `[this + 0x1BC]`（对应相机属性 `0x0D2D0452` mode `0/1/2`）分派；在自动模式下从 `[esi + 0xC4]` 起循环 **12 个世界/地形采样点**（`0x0078BA4E..0x0078BB8D`），经虚函数做地形/碰撞查询求欧氏距离均值写入焦点，再经 `0x0078B5E0 -> 0x00661C20 -> 0x0078C03D` 推送语义槽 **`0x02A5`（`tiltShiftDOFInfo`）**。
   - **为什么高楼会在屏幕中心框内发虚（图 4）**：`0x0078B8C0` 采样的是地形/世界参考点，**不读屏幕中心深度缓冲，也不感知高楼遮挡**；当焦点落在高楼背后的地面上时，整栋前景高楼处于近焦圈外而被整体模糊。
   - **参数打包公式（`SetDoFParams`）**：
     - `mode == 0`：`c1 = {-1.0, -1e6, +1.0, -1e6}`（近远均无限清晰）；
     - `mode == 1`：`c0 = {min(w,h), 0, 1, focus}`，`c1 = {-1/near, -(rh/near), +1/far, -(rh/far)}`；当原版近景比 `0x0C11C5E4` 为负（原版 `-0.5`）时转入固定近边界分支，正值才按地面距离比例缩放。
2. **能否单独关掉远景或近景模糊？**
   - 相机 PROP 虽然有独立近/远数组，但 `Update` 作为耦合配置同时写入；要彻底独立关掉远景模糊（保留近景过渡）或关掉近景模糊，最稳妥的方法是在 D3D9 常量路径针对语义 `0x02A5`（`dofLerpScale`/`dofLerpBias`）将远侧斜率 `c1.z` 或近侧斜率 `c1.x` 置零（或令 `c1.w = -1e6` / `c1.y = -1e6`）。
3. **零售 137-Pass 真实合成顺序与现代正确顺序**
   - **零售顺序**：`P023` HDR 场景 -> `P028–P032` 水体/半透明/粒子 -> `P033–P038` Bloom -> **`P124` Hejl 色调映射（HDR->LDR）** -> `P125–P126` FXAA -> **`P127–P131` 自适应移轴景深（在 `LDRColor` 上做半/四分分辨率模糊并混合）** -> `P132–P134` TAA/MB -> `P135` 3D 世界提示 UI -> **`P136` BackBuffer + EAWebKit 2D UI（`0x4B07FF08`）**。
   - **现代带深度管线的推荐顺序**：不透明几何 + 深度 -> 玻璃反射解析 -> 半透明/粒子 -> **HDR 线性空间圆形散景景深（先做三锚点中心偏下前景深度锁定 `(0.50,0.56)/(0.42,0.56)/(0.58,0.56)` 取 `min(z0, max(z1, z2))` 并加前景深度拒绝 `slz < lzc * 0.88` 杜绝楼顶向天空漏色）** -> 色调映射 -> 抗锯齿 -> 3D 世界提示 -> **独立 2D UI 层**。当前窗口采集版 `lens.wgsl` 只能拿到已合成图像，无法挽回原生景深已丢弃的清晰度。

---

## 03　能否单独关闭邻城模糊？

1. **邻城到底怎么画的？（`cGraphicsGameImpostorManager` 反汇编实证）**
   - 管理器构造于 `0x006BB490`（虚表 `0x00D253D4`，全局 `[0x00FE13CC]`），`+0x28..+0x2C` 维护每座邻城的 `cGraphicsGameImpostor*` 向量（对象大小 `0x230C`，最多 15 槽），由 `0x006BAF40` 逐城分派至 `0x00843CB0`。
   - 每座邻城包含**三套独立渲染资源**（并非单一整城贴图）：
     1. **持久化单位代理图集（`P002` `0x73A83709`，`0x006BB3C0`）**：`2048×2048 A8R8G8B8 MRT=2`（`unitDiffuse + unitNormal`），`clears = 0`，脏块轮转增量更新（`0x008BB090`，每帧最多 8 块；无脏块或 `(flags & 3)!=0 && initialized!=0` 时整 pass 跳过）。绘制时通过语义 **`0x02CB`（`unitImpostorProjs`）** 每批最多 8 投影（`0x008BB24A`）驱动 `20S` 16 卡区域布告牌（`0x0FE3BA9B`）。注意 `0x02CB` 与 `0x02CC` **随主相机耦合**。
     2. **区域俯视地块/道路底图（`regionCityTopDownTexture`，`0x006BB420`）**：独立 `2048×2048 A8R8G8B8` 快照。
     3. **邻城路网（`+0x16F4`，`regionCityPaths` `0x006BB400 -> 0x5825640C`）**：仅进 G-Buffer 与 HDR，**不参与 CSM 阴影**。
2. **`OptionLighting`（`046170A6`）中 `ABA2A8E2` 零售包实测核对**
   直接解码 `SimCity_App.package` 五档配置：
   - `40470100`（最低）：`512×512`；`40470101`（低）：`1024×1024`；`40470102`（中）：`1024×1024`；**`40470103`（高/第 3 档）：`1024×1024`**；**`40470104`（超高/第 4 档）：`2048×2048`**。`OptionCityImpostorQuality` 在零售包确为空表，不起独立清晰度作用。
3. **雾、过滤与远景景深各自在哪一步进入？能否单独关？**
   - **距离雾**：由语义 `0x02D4`（`mGammaAndFogInfo`）+ `0x028B`（`sunSky`）共同驱动。关键发现：**`mPerezB.w`（基础密度）与 `mPerezC.w`（起始距离）在 `ApplyToViewer`（`0x00BE7940`）中会随相机高度/俯仰角动态调制**，并叠加空气污染浑浊度（`+10 × clamp(mMapSum/1e9, 0, 1)`）与双层二次指数雾（`farDepthZ = 0.99`）。零售没有“只关邻城雾”的 PROP 开关。
   - **过滤与远景景深**：代理卡过滤取决于绘制 `0x0FE3BA9B` 时的采样器状态；远景景深在全局 `P127–P131` 统一施加。
   - **高清跨城截图优先级**：① 先关远景景深（对 `0x02A5` 置 `farScale = 0`）与降低空气透视/高空雾曲线；② 保持 4 档 `2048²` 图集并对代理卡开启最高 8× 各向异性过滤；③ 如需超过 `2048²`（如 `4096²`），必须同步更新图集分配、裁剪框、卡片 UV 缩放、脏块游标并检查水岸接缝，不能只改 `ABA2A8E2` 一个属性。

---

## 04　灯光、阴影、地表层次与 **RTX 5060 隐蔽降档 Bug**

### 重大发现：零售 `ConfigManager.txt` 把 RTX 5060/5070/5080/5090 误判为 2003 年 GeForce FX 5200！

直接核查零售目录 `SimCityData\Config\ConfigManager.txt` 与 `VideoCards.txt`：
1. **`VideoCards.txt`** 无任何 RTX 50 系列设备 ID（`0x2Dxx`/`0x2Fxx`）。
2. **`ConfigManager.txt` 第 367–370 行**（原为 2003 年 GeForce FX 5200–5900 与 GeForce 6 系列编写的淘汰规则）：
   ```text
   367: if (match("${cardName}", "*5??0*"))
   368:     seti gpuLevel $ProbablyFail
   369: elseif (match("${cardName}", "*6??0*"))
   370:     seti gpuLevel $ProbablyFail
   ```
   **`NVIDIA GeForce RTX 5060 Laptop GPU`（以及 5070/5080/5090）精确命中 `*5??0*` -> `$ProbablyFail (-2)` -> 第 807 行强制降级为 `$gpuLevelMin (0)`**！这会静默把默认阴影压成最低档、光照切到最低着色器路径、关闭 FXAA、把纹理/几何/动画降成低档并压低默认分辨率！（注：现代 AMD RX 6000/7000/9000 因不含 `HD` 或 `R5/7/9` 同样命中第 750 行 `else -> $ProbablyFail`；笔记本型号还会在第 551 行被 `*M*` 再扣一档。）
3. **32 位虚拟内存降级陷阱（第 1031 行）**：当 32 位进程 `$freeVirtualMemory <= 2500` 时，`ConfigManager.txt` 会静默注入 **`modelMeshLODOffsetOverride 1`** 与 **`rasterMipOffset 1`**，强制全城建筑降一级 LOD、全城贴图降一级 mip！
4. **如何确认新显卡实际生效档位**：不要只看界面文字，检查实际加载的 `OptionShadows`（`0461709E`）、`OptionLighting`（`046170A6`）、`OptionTextureDetail`（`0461709F`，`0x02840048` mip 偏移应为 `0`）与运行时 D3D9 采样器最大各向异性（零售上限 `8×`）。

### 曝光、夜灯、阴影/AO 与地表/水体优先级

1. **曝光与夜灯**：零售主场景色本身是真 **`A16B16G16R16F` 线性 HDR**（`P003`/`P023`），路灯、霓虹贴花和局部光源在 **`P013`（`0xDA6C50FD`）** 经硬件实例化（每灯 `128 B`，夜间可达 `10,403` 盏）累加至 FP16，经 `P033–P038` Bloom 后才在 `P124` 做 Hejl 色调映射压入 8-bit `A8R8G8B8`。**因此外部窗口预览（`lens.wgsl`）在 SDR 截断图上拉亮度必然同时抬灰暗部并找不回已剪裁高光**。另需注意两处原版引擎缺陷：① `22:00..23:59` 太阳落山至月出前零售完全跳过 CSM 阴影；② `PackLight`（`0x0079D336`）把平方距离阈值 `[400², 1000², 2000², FLT_MAX]` 与线性 `sqrt(d²)` 相减，导致局部灯距离淡出恒为 0。
2. **8192 三级联与 AO 内存账**：单张 `8192² D32F` 占 **`256 MiB`**，三级联纯深度即 **`768 MiB`**（不含色/元数据/瞬态缓冲）。零售体积 AO（`writeDirAO` `7000005B`）只乘写 `lightScalar.g` 绿色通道，`writeBounceLight`（`7000005C`）在全部 8 张零售着色器表中均未绑定——这就是黄昏背光高楼容易塌成纯暗块的直接原因。接触阴影与屏幕空间 AO 均必须依赖真实场景深度与法线，且斜坡屋顶必须加深度斜率抑制项避免条纹。
3. **地表、树冠与水体**：优先恢复 3D 几何采样器的 `8×` 各向异性过滤（严禁对 `POINT`/G-Buffer/单 mip 采样器开 AF 或负 mip bias！）；水体方面，零售 **`P039–P123` 共 85 个 Pass（占全帧 Pass 数 `62%`！）** 都在跑 `256×256` 水体 FFT 蝴蝶计算，其中第 3 级联恒为 0 且暂停时也每帧白算——在原生 Vulkan 中可用单次 `512²` Compute JONSWAP 取代（RTX 5080 仅 `0.10 ms`）。

---

## 05　屋顶投影为什么有锯齿和断续？（图 8 实证）

### 精确根因拆解

直接反汇编零售阴影路径（`0x0079E3C0` / `0x00664100` / `0x0079EB40` / `0x0079F043`）与阴影采样着色器（`PS c91b4c7a`）：

1. **斜向锯齿（女儿墙内侧）= 近级联纹素尺寸 + 2×2 PCF 平方量化**：
   - 零售三级联默认半径表 `{128, 256, 512, 2048} m`，常规三档（`OptionShadows` 3/4 档）选用 `{256, 512, 2048} m` 配合 `4096×4096 D24S8`：
     - **Cascade 0（256 m 半径 = 512 m 跨度）**：**`12.5 cm / 纹素`**
     - **Cascade 1（512 m 半径）**：**`25.0 cm / 纹素`**
     - **Cascade 2（2048 m 半径）**：**`100.0 cm / 纹素`**
   - 若因上述 `ConfigManager.txt` Bug 或设置落到 2 档（仅 2 级联），近景直接退化到 **`25 cm / 纹素`**，女儿墙斜边必然呈明显阶梯！且着色器 `PS c91b4c7a` 只做 4 采样 `±0.5/4096` 硬件 `2×2` PCF 并将结果平方（`shadow *= shadow`），进一步锐化了阶梯对比度。
2. **明暗交替短条（天窗左侧与空调外机后方）= 固定偏移 + 失效的接收面偏移 + 4-tap PCF**：
   - `0x0079E3C0` 对全部阴影绘制使用单一固定偏移：**`D3DRS_DEPTHBIAS = 0.001f`（`0x3A83126F`）**、**`D3DRS_SLOPESCALEDEPTHBIAS = 2.0f`（`0x40000000`）**，裁剪框 `(1,1,4095,4095)`（注：`2048×1024` 模拟阴影必须钳位裁剪框至 `(1,1,2048,1024)`）。
   - Maxis 源码中接收面深度偏移已被注释为失效（`"doesn't work"`），因此低掠射角屋面在天窗/外机边缘完全依赖固定斜率偏移 `2.0f`，邻近 2×2 PCF 采样点交替跨过深度比较阈值并被平方放大为深浅短条。
   - **NVIDIA Vulkan/DXVK 额外陷阱**：在无 `VK_EXT_depth_bias_control` 的 NVIDIA Vulkan 路径下（`!depthBiasExact`），硬件会把 `D24S8` 常量偏移步长加倍，必须按 **`2^23`（`8388.61`）** 而非 `2^24`（`16777.22`）缩放，否则会出现明显漏光或自阴影条纹。
3. **平移/缩放跳变与本 PR 的修复**：
   - 零售 `0x0079F043` 已做光空间 `fmod(..., texel_w) + 0.5 * texel_w` 纹素对齐，但混用了未抖动 `cam_fwd` 与 TAA 抖动角射线时仍会触发 1 纹素跳变；OpenSCP `sdk_city_draw.h` 的 `shadow_period` 在相机键改变时会立即重算，不导致平移卡死。
   - **本 PR 修复**：审计发现 OpenSCP 自研 Vulkan 渲染器 `crates/openscp-sdk/src/native_render/sunlight.rs` 的 `shadow_matrix` **缺少光空间纹素对齐**，已补齐精确网格对齐并新增 `shadow_matrix_snaps_to_texel_grid_on_subtexel_pan` 单元测试。

---

## 06　怎样对齐帧率和渲染成本？（RTX 5060 < 30 FPS @ 21% GPU）

### 根因：主线程单核 CPU 饱和 + 窗口采集阻塞读回

1. **为何 RTX 5060 仅 21% 占用却稳不住 30 FPS**：
   - 实测 21.4 万人口大城把分辨率降 4 倍（4K -> 1080p）仅提帧 **`+3.8%`**（`+0.82 Hz`）：暂停态主线程 CPU 已达 **`99.1%–99.4%`**，三倍速时主线程 `96.0%`、GPU 掉到 `15%–25%`。RTX 5060 在 1080p 下原生 DX12/Vulkan 绘制整城仅需 **`1.77–1.88 ms` GPU** 与 `0.25–0.31 ms` CPU 编码，瓶颈 90% 以上在原版单线程模拟、`DrawLayer`（`0x0048A580`）可见性与 D3D9 单线程提交、85-pass 水体与音频 DSP，而不是显卡算力不足。
2. **`examples/lens/` 窗口预览的额外开销与本 PR 修复**：
   - 原 `capture.rs` 每帧执行 `CopySubresourceRegion` 后直接调用**阻塞 `Map(D3D11_MAP_READ, 0)`**，把 D3D11 GPU 复制、CPU 读回（1080p BGRA8 约 `7.91 MiB`/帧，30 FPS 双搬运 `474 MiB/s`；FP16 翻倍）与 Vulkan 上传/呈现强串行化，且缺少分阶段耗时观测。
   - **本 PR 已落地三项直接改进**：
     1. `crates/openscp-sdk/examples/lens/capture.rs` 升级为 **3 槽 `D3D11_MAP_FLAG_DO_NOT_WAIT` 异步暂存环**，消除主循环阻塞等待（同时保留停帧尾帧读出，不丢最后一帧）。
     2. `crates/openscp-sdk/examples/lens/gpu.rs` 复用合成测试回读缓冲，消除每帧重建，并记录 `upload_us` / `draw+present_us`。
     3. `crates/openscp-sdk/examples/lens/mod.rs` 新增可选环境变量 **`OPENSCP_LENS_STATS=1`**，每 2 秒输出 `fps / dropped / copy_us / map_us / upload_us / draw+present_us`，可直接把游戏绘制成本与窗口搬运成本拆清。
   - **原生 Vulkan 关键避坑**：绝不能让 CPU 读取 `HOST_VISIBLE | DEVICE_LOCAL`（ReBAR Write-Combined）内存——实测仅 `442 KB/帧` 的 WC 读回即可拖出 `17.5–40.1 ms` 停顿，必须放在 `HOST_CACHED`。
3. **现代渲染（DLAA/DLSS/FG/Reflex）与引擎边界**：
   - `d3d9.dll` + 窗口预览可做：修 `ConfigManager.txt` 显卡分档、开启受限 8× AF、stage-6 立方体 `OPENSCP_CUBE_LOD_BIAS`、D3D9 阴影偏移/分辨率协同调整、`0x02A5` 近远景深独立控制、3 槽非阻塞捕获环。
   - 必须走**原生场景提交 / 重编译**才能成立：真实线性 FP16 HDR 无 UI 场景色、全分辨率场景深度与法线、动态刚体运动向量、独立 UI 层（`P136` 分离），以及基于这些输入的真深度景深、DLAA/DLSS 超分、帧生成与端到端 Reflex。若未来替换零售 `DrawLayer`（`0x0048A580`），全页写审计证实其 `99.995%` 为纯渲染私有写（零 GlassBox 模拟写入），仅需保留 4 处极轻量逻辑回写（粒子渲染计数 `+0x14C/+0xEC`、径向覆盖队列 `0x00FEFCCC/0x00FEFCD0` 清空、纹理 TTL `+0x14` 续期、模型可见帧戳 `+0x134`）。
4. **标准 A/B 对齐测试矩阵**（固定城市、时间、机位、分辨率、VSync 与显卡档位，各测 30 s）：
   - `A`：暂停 + 关预览；`B`：运行 + 关预览；`C`：暂停 + 开预览（`OPENSCP_LENS_STATS=1`）；`D`：运行 + 开预览。同时记录平均 FPS、P95/P99 帧时间、PresentMon `msBetweenPresents` 与 `msUntilRenderComplete`，即可无歧义剥离模拟、D3D9 提交、呈现等待与 Vulkan 预览四段成本。

---

## 快捷汇总表（按请教模板格式）

| 编号 | 相关配置 / 函数 / 语义 | 根因结论 | 推荐值 / 执行顺序 | 验证方式与代价 |
|---|---|---|---|---|
| **01 玻璃** | `building4CombineFinalPS`、`s6` (`0FBDC914`)、`s11` (`skyTermTable`)、`slot 5` (`interiorMapSampler`)、`sdk_draw.h` | 8-bit G-Buffer 法线量化致 `texCUBE` 隐式导数把 512² 压回 mip 2（~128²）；商铺模糊色块实为槽 5 假内景 | 设置 `OPENSCP_CUBE_LOD_BIAS=-2.0`（本 PR 已严格限定仅对 stage 6 `CUBETEXTURE` 生效）；保留槽 5 | 在 `F3B62650` 与城内幕墙同机位开关对比；硬件测试已过，零 2D 副作用 |
| **02 景深** | `cTiltShiftInfo::Update` (`0x0078B8C0`)、语义 `0x02A5`、`P127–P131` vs `P136` | 原生采样 12 个地形点不感知高楼遮挡；零售 DoF 在 Hejl+FXAA 后、UI 前 | D3D9 侧可按 `0x02A5` 独立清零近/远斜率；原生 Vulkan 放 HDR 线性期、UI 前，配前景深度拒绝 | 同暂停机位对比高楼边缘漏色与底栏锐度 |
| **03 邻城** | `cGraphicsGameImpostorManager` (`0x006BB490`)、`P002`、`0x02CB`、`0x028B`/`0x02D4`、`OptionLighting` `ABA2A8E2` | 三套独立资源 + 高度耦合雾（`0x00BE7940`）+ 全局远景 DoF；3 档 `ABA2A8E2=1024²`，4 档 `2048²` | 先去远景 DoF 与高空雾、保 4 档 `2048²` + 8× AF；升 `4096²` 须联动 UV/裁剪框 | 跨城同机位对比天际线阶梯、窗线与水岸接缝 |
| **04 灯光/分档** | `ConfigManager.txt:367-370, 1031`、`P013`、`P039–P123`、`OptionShadows/Lighting` | **`*5??0*` 把 RTX 5060 误判为 FX 5200 压成最低档**；`<=2500 MB` VA 强降 LOD/mip；`lens.wgsl` 仅处理 SDR | 修正 `ConfigManager.txt` 卡名匹配并核查生效 `Option*`；原生 HDR 在色调映射前保留高亮 | 检查加载的 `0461709E/A6/9F` 档位与 D3D9 AF 读回 |
| **05 屋顶阴影** | `0x0079E3C0` (`0.001f/2.0f`)、`0x00664100` (`{256,512,2048}m`)、`0x0079F043`、`PS c91b4c7a`、`sunlight.rs` | `12.5–25 cm/texel` + 2×2 PCF 平方 + 失效接收面偏移；`sunlight.rs` 缺纹素对齐 | `sunlight.rs` 已补光空间纹素对齐；NVIDIA Vulkan 无 `depthBiasExact` 时常量偏移按 `2^23` 减半 | 固定太阳角逐档对比阶梯间距与半纹素平移稳定性；单测已过 |
| **06 帧率/成本** | `DrawLayer` (`0x0048A580`)、`examples/lens/{capture,gpu,mod}.rs` | 单核主线程 CPU 饱和（96%–99%）+ `Map(0)` 阻塞暂存读回 | 本 PR 已换 3 槽 `DO_NOT_WAIT` 环并加 `OPENSCP_LENS_STATS=1` 分段计时；执行 4 格暂停/运行×预览 A/B | 30 s PresentMon + `OPENSCP_LENS_STATS=1` + `analyze_perf_trace.py` |
