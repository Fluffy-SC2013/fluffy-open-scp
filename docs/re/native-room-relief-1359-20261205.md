# Editor 1.35.9 假内景与窗户浮雕迁移

## 基准与对应实现

用户提供目录：`D:/ea-games/simcity_offline/entity/new-version/SC5 Asset Editor 1.35.9/ny_facade`。

- `native_controls.py` SHA-256：`ad0f3ab3c6bdec44d6dddd1ac34e2bd69c3194bad1a601e8cf8f5b508ef4e5ff`。
- `native_asset.py` SHA-256：`ed3913cfed5417f53b5436ad14b7d83d2dd0aed1035396bf64ed56b97a8d662b`。
- `native_controls.py:7–23`：窗户 domain = clamp(4 × min(|rect.x| × .5, |rect.y|) / .16, 1.8, 5.5)，gain = min(max(strength, 0) × domain, 1)。以 23/255 为平面缩放高度，反向缩放 cone；保留负高度。迁移到 `blend_native/native_projection.rs`，非窗户保留既有 Float32 运算。
- `native_asset.py:636–639`：窗户宽高比按每倍频程 8 档量化；GROUP 使用整组宽度。`:412–419,613–614`：inverseV = inverseU × aspect，同时 Base V 乘 oldInverseV/newInverseV，保留选房相位。Top UV 不变。
- `native_asset.py:372`：浮雕强度为零也保留窗户 Top 分支。
- 指定 Packager EXE（SHA-256 `db99f3e7343497c414c1d376a2687c0ac6871330f6c851125966fe39efd0ee62`）内 `engine/material_groups.py::material_layout/assign_palette_pair`：256 行参数表，超过 128 行后按完整 16 行 RGBA 列对共享调色板。按原始最后写入顺序分配列对，超过 256 个不同列对仍失败。128 行以内保留旧布局。

中国银行迁移后需要 167 个独立材质行，故参数表与调色板共享是本次公式接入的必要下游改动。没有调整行为、生命周期、夜间控制器或共享面板。导出和构建缓存版本已更新；已有项目须重新导入源 `.blend`，保存的新 LOTM 才包含这些参数。

物理比例拆分只改变参数行与 Base UV；同一原有窗户配方复用原先的贴图结果，保留原有首写者的 Base fallback 配色，防止比例拆分附带改变已验证调色板。

## 静态验证

产物、脚本和日志位于 `tmp/material-formulas-20261204/`（任务跨日沿用目录）。

- 生产原生导出模块检查：38 通过、1 条真实夹具测试单独运行；中国银行夹具通过。真实输入为用户指定的 `中国银行.blend`，现场用生产提取脚本读取。
- 生产 LOTM/材质规划/图集模块检查：14 通过，包含中国银行 167 行、参数表宽度 256 的完整图集生成、旧 128 行布局与共享列对溢出硬闸门。
- Blender 执行原作者 `relief_field` 得到的 Float32 像素与 Rust 精确一致；包含平面、负高度、正高度、cone 以及保留的 specular/alpha 通道。
- 原作者 Packager `material_layout/assign_palette_pair` 与中国银行输出参数行及完整 512×16 调色板逐项一致：167 行、84 个共享列对。
- 比较前已对修改前、修改后同源导出文件分别验 SHA-256。位置/法线/切线/Top UV 顶点多重集合不变；normal、tint、palette、interior 贴图绑定集合的原始 PNG 字节不变。几何组因物理比例细分由 124 增至 175，三角形数保持 61052；浮雕 shader map 和 Base UV 是预期修改。

修改前 LOTM：`6a90597ddb05988fe4bbe029ba5807c25d0cc6a1a1906833dae69e78693f8187`。
修改后 LOTM：`ed6bd9aec7e9ade3755d4e31ebbc5e71934f9f2bcaf82e0d7acf27f0726de4e4`。

以上是导出与材质图集检查，不是成包或游戏内验收。未部署、未更改游戏包集合、未启动游戏。最终日间/夜间假内景透视及浮雕效果仍由用户确认。
