# 地面统计图的空间显示边界（2026-12-09）

## 用户运行证据

兰州 8K 地图中建筑高亮位置正确，但地价正负影响色块缩在中央 2048 米范围。
此前煤、油、矿和地下水也有同类显示错位，资源在真实位置仍可用。
用户确认风力显示已覆盖全图。不能因此改动原版地价、资源或设施作用规则。

## 正版资源证据

只读来源：`D:/real-ea/SimCity/SimCityData/SimCity_App.package`。
导出的源码与编译缓存：`tmp/map-dataview-20261209/40212002-*.bin`、
`40212004-*.bin`。解析脚本 `audit.py` 与结果 `contour-shaders.json` 同目录。

源码片段的实际显示链包含：

```hlsl
float2 controMapUV = worldPos.xy / 2048.0 + 0.5;
// PS 从 VS 输入读取 controlMapUV
float2 ecoMap = bicubic(contourMap, controlMapUV, texSize, texelSize);
// terrainDataViewBlendOverlayPS
color = abs(worldPos.x) < 1024 && abs(worldPos.y) < 1024 ? color : baseColor;
```

这构成两个独立约束：UV 将整张模拟纹理投到 2048 米范围，颜色输出又在
±1024 米外退回基础颜色。8192 米场中世界坐标 3000 对应的纹理位置为
`3000/8192+0.5`；按旧显示映射，它出现在世界坐标 750，符合四倍缩小现象。
扩大裁剪边界而不修 UV 不会解决位置问题；只修 UV 则框外仍无色块。

四档画质的编译像素库各定位到 4 个具有 `contourMap` 参数的 shader，合计
16 个变体；各有 -1024 常量。常量的所有用途仍需逐指令核对，不能批量把
所有 ±1024 或 2048 替换，因为地形高度编码也使用这些数值。

社区 `cContour::ApplyToTerrain` → `cTerrainDataView::SetGraphicsMap` 以及
原版统计材质消费路径支持上述来源。开发版材质 CPU 代码存在固定 2048
参数，但零售旧反编译的布局不同；不把开发版地址或该参数写法直接用于补丁。

## 修复边界与当前状态

保留模拟纹理内容、颜色阈值、地价增减量、设施半径、原版交通规则。
需要调整的是统计纹理的世界坐标映射和地面色块裁剪范围，并保证原版城市
仍使用原范围。风力作为用户确认的对照项，其显示路径不做批量修改。

现有 `runtime_targets::patch_shader_library` 只处理 controlDecalPS 和具有
heightMapUV/topDownUV 标记的部分像素常量，不能据此声称已经覆盖地形统计图。
下一步需确认对应顶点 UV 与像素裁剪指令，选择可随当前地图切换的参数入口；
不能用全局固定 8192 的新修改破坏原版地图。

本轮完成显示链定位与四档编译缓存盘点，尚未生成或部署修复运行库。
游戏文件、EXE、存档和已验收交通配置均未修改。
