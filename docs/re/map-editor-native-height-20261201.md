# 游戏原生自动高程

## 原生证据

开发版反编译 docs/source-code/SimCity-dev-ida.c:225627 的 PointSampleCachedHeightMapTile（0041D2E0）使用 uint16样本 × 0.000015259022 × mHeightMapScale + mHeightMapBias。225380–225389 从配置95887CE7、91EECE40读取scale/bias。210255的抹平笔刷反向映射为 z/2048+0.5。

只读运行现有map_scalars_probe核对实际安装SimCity_Game.package，00B1B104:40232000:A2E2DF52中scale=2048、bias=-1024；日志tmp/map-stage1-audit/native-height-scalars.log。因此规范为 z=raw/65535*2048-1024。该换算不从PNG恢复地理元数据，也不是根据图像min/max重新拉伸。

## 自动导入与生成

新灰度图导入、新噪声生成显式保存generation.nativeHeights=true。8位图转成16位归一化样本；16位PNG保持原样本，输入图片上限8192平方且北向图片翻到原生南向行序。噪声算法本身仍为工作台算法，只将其归一化结果按原生高度编码，不冒称已移植Maxis噪声shader。

新空白文档预置自动模式，已有文档缺字段保留旧算法和字节结果。旧项目可点击“按游戏规则重新计算高程”转换，无需填写黑白坐标。此前刚加入的手工黑白字段已移除。海平面仍是独立水面设置。未改写已验证半水湾默认文档。

预览、正式高度场、笔刷单位和吸附道路使用相同原生标量。自动模式预览heightDiv=65535/2048、heightBias=-1024；既有模式继续原契约。没有显示夸大倍率。

## 范围

这定义游戏内自动高程，不能声称无元数据PNG的地理高差自动恢复为CotaMap约933米。用户圣迭戈图需在新后端启动后通过自动模式核验。本轮不部署、不启动游戏。

## 静态验收结果

前端21项及后续旧文档显式转换/语言切换5项通过；类型和ESLint通过。原生转换内核2项、全高度范围缩略图1项通过；mod_flow44通过10默认忽略。显式启用真实资源包的灰度图和噪声保存→票据→构建→写盘回读测试1项通过，分别输出1573be95e1b78180434ab29a95fcef0f1b0b394b4d75c1c488b296fbaa41042b和a2c5e94a5fc940c82c0fb339a60b875e8ec088a1e3b2454e5e80b6bf7bae6d46。该探针复用默认样本交通骨架，仅证明静态新高程链路，不冒充用户最终规划或游戏运行。

该实包检查复现了旧缩略图RGB u8相加溢出，已仅将高亮颜色相加改为饱和运算并补65535高度回归。随后显式半水湾基线测试1项通过，整包仍逐字节相同b4006bba97f5b26e34b072e91ed68b8156670e2ff8fedf19429923cc203fccc1。日志为tmp/map-stage1-audit/native-height-{scalars,final-regression,packages-complete,final-baseline,artwork-test}.log。

## 桌面实操

用户允许的开发版通过npm run dev:desktop完整重建（1m46s）。正常进入项目25地图测试-1201，地形生成页点击一次“按游戏规则重新计算高程”，预览自动变为-1024.0～1016.0米；未填写黑白高度，也未使用显示倍率。点击保存后磁盘schema为editor-e7a08d928614ecfa.json，generation.nativeHeights=true，原PNG引用不变，海平面-900，当前路线0。旧base/amplitude仅为兼容字段，不参与自动计算。实际三维场景已看到山脊、沟谷、水面与海岸；撤销按钮在右上角。当前仅开发版更新，未替换安装EXE；没有部署或启动SimCity。
