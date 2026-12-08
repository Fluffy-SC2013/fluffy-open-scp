# 原生地图打包不依赖 EXE（2026-12-08）

修复提交：`72def75b`（应用），`bd853c71`（SDK）。

之前发布器把 F0 高度图的尺寸观察结果自动声明为 EXE runtime 依赖，封装时调用了只接受已验证 EXE 哈希的旧 Frontage 构建器。现在保留地图数据校验，把尺寸记录为 `org.openscp.map-dimensions`；原生地图只预构建并携带共享 UI，bundled runtime 的 EXE 字段为 null。安装器仅在显式声明 EXE runtime 时校验该契约，不再从尺寸推断。

本地参考：`D:/rust/packages/Simoder/crates/simoder-core/src/binary_resolver.rs` 支持已验证 RVA、唯一特征匹配和回退；这是运行时符号解析依据，不是地图生成流程的证据。此次原生地图打包完全不需要调用 EXE 解析器。

## 实际样本

使用原项目的隔离副本，走 Actions 相同的 saved-project 构建入口、最终 SCMOD 封装、完整校验和 SDK 隔离安装。UI 构建输入来自当前正版 `D:/real-ea/SimCity/SimCityData` 的副本。每个样本分别测试无 EXE、任意未知字节 EXE、当前正版 EXE，三次 SCMOD 哈希完全一致。

| 样本 | 原生包 SHA-256 | SCMOD SHA-256 |
| --- | --- | --- |
| lz | `654a1ac2cc48a4ff477c968bdf1c5f0eab9cd0918f64c58ee9a1b794bb42fc8e` | `fdd5cf8d2bf877cf5f836827898358a5f10727a025ee54ded7490045e763e0d9` |
| sf | `f14800f0eb5aba86b823f159aadbd3aedb68113b0331199b6b4d9a3fb132d307` | `e2048ed6a46173b5b5b2d53563cf283b7101b5a72bbb39d16a88183d7ea0e199` |

兰州原生包与失败发布任务中已成功生成的原生包逐字节哈希一致；旧金山没有可用的旧原生包对照，不宣称旧包等价。原项目 package.json 哈希未变。生成的 SCMOD 无 EXE 载荷或 map-runtime 依赖，安装后共享 UI 均存在，未生成 Frontage 或 EXE 目录。

## 检查

- 两个真实样本各三种 EXE 条件：打包和隔离安装全部通过。
- 应用 distribution 回归：22 通过；两个显式忽略的真实样本已单独运行通过。
- 应用本地安装器 unified：6 通过。
- SDK distribution 相关单元、契约、安装更新、回滚和 doctest：43 项实际执行通过。旧 map_install 测试因未提供其旧 EXE 夹具直接返回，不计入实际执行数。
- 游戏内运行未执行，未启动游戏或修改真实安装目录。

复现入口：设置 `OPENSCP_MAP_PACKAGING_SAMPLES` 指向 `tmp/map-native-packaging-20261208`，执行标准 `scripts/run_lib_tests.py`，过滤 `distribution::native_map_samples --ignored --nocapture`。样本记录、产物及报告保存在该 tmp 目录。

Dawn 需升级至 openscp-sdk 0.3.5（scmod-install 0.2.3），保持已有 features，使用统一 archive_install 入口。新包要求 bundled-runtime capability >=1.1.0，防止旧安装器错误解释。Dawn 不构建 EXE，也不根据地图尺寸要求 Frontage。

SDK 0.3.5 / scmod-install 0.2.3 已发布；独立 crates.io-only 消费者对这两个实际 SCMOD 的安装回归通过（无 EXE）。下载包、注册表与消费者锁文件校验和一致；发布源码均为 bd853c71。

## 正版运行验收失败（2026-12-08，用户实测）

用户可以显示区域、创建“兰州正版测试s1”，但进入城市时报“目前无法载入该城市”。这推翻了“移除 EXE 限制后当前大城配方即可在原版运行”的假设；上文打包与安装通过仅限该层，不是可玩验收。

只读核验当前正版部署与实际存档：

- 已部署兰州原生包 SHA-256 仍为 `654a1ac2cc48a4ff477c968bdf1c5f0eab9cd0918f64c58ee9a1b794bb42fc8e`。
- 新存档城市 UID 1026、模板 OpenSCPLanZhou、environment D818B3A4 均吻合；ticks=0。
- 城市 EGB 与包内对应 bootstrap 完全相同，SHA-256 均为 `4e5439afffe48e37d4e6de0d5f59a1ce924749a62f6e7dc4a3c50a102d58eaca`。它是 v17，引用 script ID 622B9CD7 / version 257365692，33 张 EcoMap 均为 512×512。
- 对应正版 `SimCity-Scripts_257365692.package` 的 SimProperties 为 CellBounds 128×128、PlayArea ±1024 米。安装目录与当前 Roaming 缓存该脚本包 SHA-256 均为 `f38cd611e69b1c0193997e78180af8d17530a877c862030e113e2415a1e6f7db`。
- 这是静态可复现的加载配置不一致，尚无本次实时调用栈来确定实际返回失败的指令。不能把它扩大成“所有大地图必须改 EXE”，也不能把删除打包限制当成已经补齐原生配置。
- 存档 MetaData 的 template.postcard 为 missing_region_template.png；截图中的错误存档卡片另有元数据问题。

本轮没有改游戏文件、EXE 或存档，也未重新部署试探包。后续需闭合独立地图脚本配置与 bootstrap 的加载契约，并检查物理、道路、地形回写的尺寸消费者；不能全局覆盖原版城市脚本。测试证据在 tmp/map-native-packaging-20261208/retail-load-diagnosis.txt、retail-script-config.txt、retail-load-failure.json。
