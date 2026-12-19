# SDK 0.3.13 候选升级记录（2026-12-19）

本记录取代 SCP-80 临时版本验证中有关哈希、锁文件与安装器补丁的结论。
只在 dev/native-sdk 准备版本，未向 crates.io 发布。应用工作区仍沿用现有依赖。

## SCP-81 安装器与序列化依赖

- SDK 工作区、SDK 和 SCMOD 的独立消费测试锁文件统一采用 serde、serde_core、
  serde_derive 1.0.230。发布包依赖继承工作区下限，避免消费端继续选中已撤回的 1.0.229。
  pin-project-lite 的已撤回锁定项升级到 0.2.19。
- scmod-install 0.2.11 的 R5–R12 八组契约与 SHA-256 对照原 OpenSCP 本地安装器逐一核验。
  64 种组合按修订号保留已安装的新版本。未知文件默认拒绝，保留或替换本地文件的决定
  不能授权归档。重复成员拒绝。未来版本只接受合法日历日期和规范修订号，经独立授权后
  才能加入当前宿主的信任目录。旧版本、摘要或修订号冲突不能覆盖已有绑定。
- 对安装器授权和文件决策的验证使用合成数据，未部署、未改动游戏文件。
  两端仅使用打包后的注册表版本，验证时删除了 OpenSCP 临时副本的旧 R9 注册表补丁。
  原有工作区内本地建筑 SDK 0.1.2 仍单独存在。

## 升级步骤

| 消费端 | 清单调整 |
| --- | --- |
| Dawn 0083dd18 | dawn-sdk 正常和开发依赖均指定 openscp-sdk =0.3.13，保留原功能组合 |
| OpenSCP 17e3419a | 删除根清单对本地 scmod-install 的旧 patch。src-tauri 指定 openscp-sdk =0.3.13，src-tauri 和 probes 的 scmod 指定 =0.2.3 |
| OpenSCP 本地兼容依赖 | crates/openscp-sdk 注册表 rw4 指定 =0.12.1。crates/scmod-install 指定 dbpf =0.12.1、sc-properties =0.12.2、scmod =0.2.3、sc-launch =0.1.5、sc-save =0.2.2 |

从各应用原有锁文件更新解析，OpenSCP 同步更新 pin-project-lite。
发布后需按正式注册表重建并审核应用锁文件，不能直接复制本次本地候选的校验值。
本次用 Cargo 本地注册表复核，冻结检查可执行
`python -B scripts/verify_sdk_consumers.py <stage>`。要求 stage 下有 registry、
openscp-next、dawn-next 与各自解析后的锁文件。验收脚本同时检查包名、版本、清单、
消费图、绑定策略和锁文件。实际应用切换依赖与发布由后续操作单独完成。

候选版本按 dbpf、scmod、sc-launch、openscp-extension → rw4、sc-save、
openscp-extension-host → sc-properties → scmod-install → openscp-sdk 的顺序准备。
封测收尾以[最终归档记录](sdk-0.3.13-closed-beta-20261219.md)为准。此前编译使用的 SDK SHA-256 为
`74d5bde187442ee8fd73da2b5595cdf9857438c18ed43782c4b2c04b2dcd121b`。

离线测试共 69 项通过，包括 7 项安装器策略、31 项 SCMOD、19 项 SDK、
7 项独立消费者和 5 项 Dawn 测试。另用反向检查确认修改任一已核对的绑定或回退 serde
版本会使升级检查失败。消费端只提供升级建议，实际接入由各自会话负责。
本轮仅覆盖 Windows x64 主机离线兼容性，不包含游戏、图形运行时或其他平台的行为验证。

## SCP-82 地图能力

Simoder 的接入示例见 [examples/scmap](../examples/scmap/README.md)。
0.3.13 先提供可独立消费的 EcoMap 数据读取、按环境编号校验和局部格网补丁。
示例以 Cargo 别名 scmap 引用 SDK 的 properties 功能，不启用安装器或启动器。
该名称不是已发布的新 crate。原始 EcoGame 字节与编辑器地图项目是不同层次的数据。
现有 write_state 只适合生成合成输入，不能作为保真存档写回接口。

应用内 sc-map 的 dbpf 和 sc-properties 仅指定路径，离线 cargo package 因缺少版本失败。
即便临时补齐版本，按 0.3.13 同批 dbpf 和 sc-properties 编译仍有 47 条报错，
涉及 region_state::authoring、highway_traffic、observe_unit_ranges、
region_write::authored_heightmap_entries 和 dbpf::memory::entries 等应用分支接口。
因此不在此版本直接打包整个编辑器。

后续先和 Simoder 确认需求是解析 EcoMap、原生高度场、路网还是新建地区。
首选复用现有 properties 与 package 入口。原生高度场的编码及行方向应独立验证，
不能与生态格网混用。新建地区需要先解决两支底层 API 差异和可再分发资源边界。
独立 scmap 包名、兼容承诺及版本维护尚未决定，不随本次候选对外发布。
