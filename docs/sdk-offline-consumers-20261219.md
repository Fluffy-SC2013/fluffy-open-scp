# 2026-12-19 离线候选复核（SCP-78 / 79 / 80）

以 SDK 提交 `45cdcae7` 的 Git 快照为输入，不含工作树里的道路与场景草稿。
版本号只在临时清单中调整。SDK 工作区仍是 0.3.12，未发布，也没有修改应用的清单和锁文件。

### 交付与限制

- SCP-78 在 `distribution + package` 下提供 `distribution::catalog::CatalogCache`。
  输入是宿主取得的有序字节快照。两个包冷读解析 2 次，热读 0 次，换序或修改后重新解析 2 次。
  缺少身份、预算超限、失联、原始数据损坏均已覆盖。目录摘要只覆盖有序索引。
  每次仍要完整计算输入哈希。小样本热读慢于直接解析，不能声称减少磁盘读取或游戏启动时间。
- SCP-79 在 `extensions` 下提供 `ProjectEvents`。宿主明确发出项目、物料与计划事件，
  以项目和操作号隔离，回传顺序、所有者及输入输出摘要。只在变换成功后提交结果。
  两个产品现有功能组合都没有启用此事件接口，独立消费者验证了新 API。
- OpenSCP 当前的注册表功能组合不含 `package`，本地建筑 SDK 的同名功能不会跨版本合并。
  若要使用目录缓存，需在新 SDK 依赖上显式启用 `package`。Dawn 现有组合已间接启用它。
  两个产品均未实际接线新 API。

### 临时版本顺序

同一行可并行准备，后续层精确锁定上游。sc-save、scmod-install 和
openscp-extension-host 的版本随依赖调整，以免同时拉入不兼容的精确约束。

1. dbpf 0.12.1、scmod 0.2.3、sc-launch 0.1.5、openscp-extension 0.1.1。
2. rw4 0.12.1、sc-save 0.2.2、openscp-extension-host 0.1.1。
3. sc-properties 0.12.2。
4. scmod-install 0.2.11。
5. openscp-sdk 0.3.13。

用 `cargo package --offline --no-verify --registry crates-io` 在干净的 SDK 快照对上列十个包
联合打包，rw4 在打包工作区显式关联同批路径。验收使用 Cargo 生成的注册表索引和
`.crate`，将它们与本机已有的离线依赖放入临时 local-registry。未向远端写入。
本次 SDK 包 SHA-256 为 `d2f6c0dc54b90a0a34adeb943213e88cd14d6ad039b3debe65977a6d1cb2467a`。
本机离线索引提示锁定的 serde 系列 1.0.229 已撤回，正式发布前需复核锁文件并重跑检查。

### 消费端快照和升级条件

两款应用的原始依赖基线及下述临时候选配置均通过 cargo check。旧版本直升的冲突单独记录。

- Dawn `0083dd18`。将 dawn-sdk 的正常和开发依赖从 0.3.12 同步调整为 0.3.13，保留功能集合。
- OpenSCP `17e3419a`。使用本机同一份 blend-atlas、b4_shader.py 和 window_frame.py 作为构建输入。
  单改注册表 SDK 0.3.10 为 0.3.13 时，旧本地安装器要求 sc-save 0.2.0，解析失败。
  临时副本同步调整 src-tauri 和 probes 的 scmod、本地 scmod-install 的 dbpf、sc-properties、
  scmod、sc-launch、sc-save，以及本地 openscp-sdk 的注册表 rw4。均采用上列版本。
  保留建筑 SDK 0.1.2 的 package 和 properties，注册表 SDK 的 save 和 distribution。
  现有安装器路径补丁仍指向 0.2.8，候选消费图实际使用 0.2.11，正式切换前需单独核对
  安装器信任策略。编译结果不代表已验证部署行为。

### 复核

在项目 tmp/ 下的验收目录中保留 registry、openscp-next、dawn-next 及两份已解析的锁文件。
运行 `python -B scripts/verify_sdk_consumers.py <验收目录>`，核对压缩包身份、锁文件哈希、
实际功能图和两款应用的冻结离线编译，另检查 dawn-sdk 测试目标。仅查依赖使用 `--graph-only`。
测试包和产物不进仓库。

- SCMOD 31 项，包括旧包字节一致、损坏、所需能力缺失和非法链接。
- SDK 19 项，包括合成、静态生成与存档预检。真实资源抽样中，建筑样本从 268836 降至
  77512 字节，地图样本从 62552 降至 21673 字节。数值只描述测试归档。
- 独立注册表消费者 7 项，覆盖协商、目录缓存和宿主事件。
- Dawn 4 项，覆盖旧包与损坏包、媒体顺序、明确构建约束及可移植包的平台与产品限制。

以上覆盖 Windows x64 的离线编译与指定夹具。没有启动游戏或产品，没有验证游戏内表现、
生产安装、其它平台或全量 UI。
