# 启动器同构的 SDK 分发基础设施基线：实施计划

日期：2026-11-29。

状态：**计划，尚未实施**。本文记录范围、设计、执行顺序与验收方式；落库不表示任何功能已经实现或通过验收。实施前需先确认第 2 节的三项选择。

依据：[SCMOD 模组分发格式与存档 SDK 规划](https://github.com/FluffyChi-Xing/fluffy-open-scp/blob/488ab6d47317a97c20dc7d1dbd8c37ec88bfec2d/docs/scmod-distribution-and-save-sdk-plan-20261129.md)（提交 `488ab6d4`，位于 `dev/rendering-optimisation`，不在本分支）。本文交付该规划 §10 的第 1、2 步，作为启动器开发的起点。

## 1. 背景

启动器要与 OpenSCP 共享同一个 Rust `openscp-sdk`，使 OpenSCP 发布的内容被启动器按同一份合同识别和检查。规划落库前对 SDK 做了一次能力审计（2026-11-29），与本计划相关的事实如下。审计的完整结论记录在项目上下文（快照 `ctx-mx1n1hhq-ae80af20`）。

### 1.1 SDK 现状

- `openscp-sdk` 0.1.0 是 `dbpf`、`sc-properties`、`rw4`、`sc-format` 的重导出门面，自身只有 `resource::checked_id` 和带 `code()` 的 `Error`。
- 规划所需的分发容器、清单、身份版本、依赖求解、安装事务全部没有实现。规划专属标识符在全仓只命中规划文档自身；没有任何 crate 声明 `zip` 或 `semver` 依赖；`sha2` 只出现在 `src-tauri`、`ui-preview`、`probes`。
- [发布合同](native-sdk-0.1.0-release.md) 把 MOD manifest、冲突赢家、部署和运行期热加载列为“不纳入首发”。本计划属于 0.1.0 之后的范围扩张。按合同，0.1.x 补丁保留既有签名、类型身份和 error code。
- 仓库内没有任何成员依赖 `openscp-sdk`，应用直接使用四个底层 crate。因此本计划可以完全限制在 `crates/openscp-sdk`、检查脚本、CI 和文档内。

### 1.2 可复用的既有实现

| 既有实现 | 位置 | 在本计划中的用法 |
|---|---|---|
| 有预算的内存包读取 | `crates/dbpf/src/memory.rs` | `MemoryPackage::parse_with_limits` 在索引分配前检查输入大小与条目数，用于容器内 package 的结构探测 |
| 有界解压写法 | `crates/sc-properties/src/region_state.rs`、`src-tauri/src/map_resources.rs` | `take(LIMIT + 1)` 再判超限，是 `budget` 模块的样板 |
| 路径越界检查 | `src-tauri/src/mod_flow.rs` 的 `safe_path` | `paths` 模块沿用其规则，并补 Windows 保留设备名 |
| 流式 SHA-256 | `src-tauri/src/mod_flow.rs` 的 `digest` | `digest` 模块沿用 1 MiB 缓冲与小写十六进制输出 |
| 基线指纹校验 | `src-tauri/src/map_resources.rs` | 后续存档步骤照搬，本计划不涉及 |
| 写盘回读 | `src-tauri/src/map_resources.rs` | 后续安装步骤照搬，本计划不涉及 |
| 独立消费者与检查脚本 | `crates/openscp-sdk/tests/consumer`、`scripts/check_native_sdk.py` | 直接扩展，做成启动器可照搬的模板 |

### 1.3 分支事实

- `master`（`3bf87808`）与规划分支上的 `d36236ac` 树完全相同。
- `dev/native-sdk` 是 master 加 9 个 SDK 提交；`dev/rendering-optimisation` 是 `d36236ac` 加 19 个提交。
- 两边都改到的路径只有根 `Cargo.toml` 与 `Cargo.lock`。
- 规划分支没有 `crates/openscp-sdk` 源码，只有一个孤立的 `tests/consumer/Cargo.lock`（提交 `3560b814`）。本分支把它列入 `.gitignore`，日后合并需要处理。

## 2. 待确认的三项选择

向用户提问时未获回答，以下按推荐项写入。**实施前需逐项确认，任何一项改动都会改变后面的执行内容。**

| 选择 | 默认（推荐） | 备选 | 影响 |
|---|---|---|---|
| 范围 | 合同层 + `.scmod` 容器读写 | 仅合同层；或再加 package 的 TGI 与摘要索引 | 仅合同层时启动器读不了任何文件；加索引时体量明显变大 |
| 同构落点 | 启动器直接依赖 `openscp-sdk`，本次只在本仓库扩展 SDK | 另建启动器仓库骨架 | 后者需要仓库名与技术栈，属于另一个项目 |
| 基线分支 | 从 `dev/native-sdk` 切出 `dev/sdk-distribution`，不合并规划分支 | 先合并 `dev/rendering-optimisation` 再开发；或直接在 `dev/native-sdk` 上改 | 合并会让四个已发布 crate 的源码与 0.12.0 产物不一致，日后再发布必须重做消费者矩阵验证 |

## 3. 范围与边界

只改：

- `crates/openscp-sdk/**`
- `scripts/check_native_sdk.py`
- `.github/workflows/native-sdk.yml`
- `docs/`（新增合同文档）
- 根 `Cargo.lock`（依赖解析）

不改：`crates/dbpf`、`crates/rw4`、`crates/sc-format`、`crates/sc-properties`（保持与已发布 0.12.0 字节一致）、`src-tauri`、`src/`、SQLite、任何已部署包。

不做：未经要求不提交或推送；不改版本号；不发布到 crates.io；不启动游戏。审计发现的 RW4 无界预分配与有损 `write_state` 不在本计划内，见第 9 节。容器读取路径不调用 `Rw4File::parse`，也不做任何存档写入。

## 4. 设计

### 4.1 Features

全部默认关闭，默认依赖树保持 43 个包不变。

| Feature | 依赖 | 说明 |
|---|---|---|
| （无） | 无 | `diagnostic`、`budget` 始终可用 |
| `digest` | `sha2` | |
| `identity` | `semver` | |
| `distribution` | 启用 `digest`、`identity`；另加 `serde`、`serde_json`、`zip` | `zip` 取 `default-features = false, features = ["deflate"]`，纯 Rust，支持 i686 |

### 4.2 模块

均位于 `crates/openscp-sdk/src/`，纯函数、显式输入输出、无模块状态。

| 模块 | Feature | 内容 |
|---|---|---|
| `diagnostic.rs` | 无 | `Code`、`Phase`、`Source`、`Diagnostic`、`Cancelled`、`Observer`、`Progress`、`Verdict` |
| `budget.rs` | 无 | `Budget { max_input_bytes, max_entries, max_entry_bytes, max_total_decoded_bytes }`、`LimitedReader` |
| `digest.rs` | `digest` | `Sha256([u8; 32])` 与流式 `from_reader` |
| `identity.rs` | `identity` | `ModId`、`Comparator`、`Requirement` 与求值 |
| `paths.rs` | `distribution` | `RelativePath`，解析即校验 |
| `manifest.rs` | `distribution` | 清单 v1 的 serde 结构与校验 |
| `container.rs` | `distribution` | `Container::read`、`VerifiedContainer`、`Container::write` |
| `examples/inspect_scmod.rs` | `distribution` | 打印清单与校验结果 |

`error.rs` 只新增一个变体 `Diagnostic`，既有 9 个错误码不动。

### 4.3 合同

**MOD ID**：反向域名形式，如 `org.example.hope-building`。至少 2 段，字符集 `[a-z0-9-]`，每段 1–63 字符，首尾不是连字符，总长不超过 253。

**版本**：SemVer 2.0，直接使用 `semver::Version`。

**版本范围**：空白分隔的比较器列表，如 `>=1.0.0 <2.0.0`；支持 `=`、`>`、`>=`、`<`、`<=`。按 SemVer 优先级求值，不引入 cargo 的通配、caret 与预发布特例。遇到无法解析的版本返回 `Unknown`，对应规划 §4“历史不可解析版本返回未知”。

**清单 v1**：

```json
{
  "format": "openscp.distribution",
  "format_version": 1,
  "id": "org.example.hope-building",
  "version": "1.2.0",
  "name": { "zh-CN": "希望大厦", "en-US": "Hope Building" },
  "runtime": {
    "game": "simcity-2013",
    "requires": [{ "id": "org.openscp.panel-runtime", "version": ">=1.0.0 <2.0.0" }],
    "conflicts": []
  },
  "files": [
    {
      "path": "payload/building.package",
      "kind": "package",
      "role": "building",
      "install_policy": "resource-deploy",
      "target": "game-data",
      "sha256": "<完整 SHA-256>",
      "size": 123456
    }
  ]
}
```

字段取值：

| 字段 | 取值 | 依据 |
|---|---|---|
| `kind` | `package`、`egb`、`metadata`、`asset` | 规划 §3 的目录树 |
| `install_policy` | `resource-deploy`、`save-import`、`save-update`、`none` | 规划 §6 的三种安装策略 |
| `target` | `game-data`、`user-packages` | 归档脚本写 `SimCityData`；`deploy_game_mod` 写 `SimCityUserData/Packages` |

- 结构使用 `deny_unknown_fields`，与面板 `Dependency` 的惯例一致。
- `format_version` 不是 1 时返回 `manifest.unsupported_version`。
- 三个枚举标记 `#[non_exhaustive]`，日后新增取值属于兼容变更。
- 本计划只定义 `save-import` 与 `save-update` 的声明，不实现其执行。

**容器读取规则**（全部通过前不暴露任何文件字节）：

1. 魔数为 `PK\x03\x04`。
2. 拒绝绝对路径、盘符、`..`、符号链接条目、加密条目。
3. 路径完全重复，或大小写折叠后碰撞，即拒绝。
4. 条目数、单条解压大小、总解压大小不超过 `Budget`。
5. 根目录恰有一个 `package.json`，解析并校验清单。
6. 除清单外的每个条目都必须在 `files[]` 中声明并带哈希。这一点比规划草案更严：图标与 README 也要校验。清单中声明而容器中缺失的条目同样拒绝。
7. 逐条流式比对 SHA-256 与大小。
8. `kind: package` 的条目用 `MemoryPackage::parse_with_limits` 做结构探测；未启用 `package` feature 时只查 DBPF/DBBF 魔数。`kind: egb` 的条目只查 gzip 魔数并原样保留字节。

**容器写入**：确定性 ZIP。条目排序、固定时间戳、固定压缩级别、UTF-8 文件名，相同输入得到相同字节。

### 4.4 诊断合同

- `Diagnostic.code` 是稳定字符串，沿用现有 `openscp.<域>.<原因>` 形式。`Phase` 用 kebab-case，与应用 `StageEvent.stage` 同风格。
- `Observer::event(Progress) -> Result<(), Canceled>`：进度由宿主接收，取消由宿主返回。
- 宿主映射：OpenSCP 前端已把后端错误码原样当作 i18n 键，如 `flow.deploy_panel_runtime_missing`，`Diagnostic.code` 可直接对接；`Progress` 可映射为 `StageEvent`。审计注意到部分现有后端码没有对应词条，如 `deploy_failed`，所以合同文档必须附完整的错误码清单，两个宿主各自维护 zh-CN 与 en-US 词条。
- 初始预算默认值待确认：输入 2 GiB、条目 4096、单条 2 GiB、总解压 8 GiB、清单 1 MiB。调用方可覆盖。

### 4.5 合成样本与测试

- `crates/openscp-sdk/tests/fixtures/scmod/`：由代码生成的合成样本，含两个 package、一个 egb、图标与清单，不含任何游戏数据。`expected.json` 记录每个篡改变体的预期判定。另有可复现性测试，断言重新生成的字节与入库样本一致。
- `tests/distribution.rs`：规划 §10 的篡改矩阵，覆盖错误哈希、坏 ZIP、`../`、绝对路径、大小写碰撞、超限解压、未声明条目、未知 `format_version`、重复条目、同 ID 同版本不同字节。
- `tests/identity.rs`、`tests/diagnostic.rs`：表驱动测试。
- `tests/consumer/src/launcher_workload.rs`：置于消费者 crate 的新 feature `distribution` 之后，读取同一份入库样本并断言与 SDK 自身测试相同的判定，对应规划 §10“同一份 fixture 验证两宿主结果一致”。
- 既有 `tests/contracts.rs` 不动。

### 4.6 工具与文档

- `scripts/check_native_sdk.py`：组合元组增加 `digest,identity`、`distribution`、`package,distribution`，共 11 种；消费者跑两遍，即默认与 `--features distribution`；禁入依赖检查覆盖两棵依赖树。
- `.github/workflows/native-sdk.yml`：rustdoc 改为 `--all-features`；i686 消费者步骤追加 `--features distribution`。
- `crates/openscp-sdk/README.md` 更新功能表并增合同章节；`CHANGELOG.md` 增“Unreleased”。
- “八种组合”的表述只改描述检查脚本现状的一处，即 `docs/native-sdk-simoder-workload.md`。`docs/native-sdk-0.1.0-release.md` 与 README 里的两处是历史验收记录，保持原样。
- 新增合同文档，记录定稿的 ID 语法、版本规则、清单 v1、取值、错误码清单与限额。

## 5. 执行顺序

1. `git switch -c dev/sdk-distribution`。
2. `Cargo.toml` 加 features 与可选依赖，更新 `Cargo.lock`。`zip` 不在锁文件里，需要联网拉取；离线则停下汇报。
3. `diagnostic` 与 `budget` 及测试。
4. `digest`、`identity` 及测试。
5. `paths`、`manifest` 及测试。
6. `container` 读写、示例、合成样本。
7. 消费者 `launcher_workload`、检查脚本、CI、文档。
8. 跑第 6 节的完整验证。

每一步结束都要通过 `python scripts/check_native_sdk.py`。

## 6. 验证

- `cargo fmt -p openscp-sdk --check`
- `python scripts/check_native_sdk.py`：11 种组合、四个底层 crate 回归、消费者两种形态、禁入依赖。
- `cargo doc --locked -p openscp-sdk --no-deps --all-features`，并设 `RUSTDOCFLAGS=-D warnings`。
- i686：`cargo test --manifest-path crates/openscp-sdk/tests/consumer/Cargo.toml --target i686-pc-windows-msvc --features distribution`。本机未装该 target 时如实报告未运行。
- `cargo run -p openscp-sdk --features distribution --example inspect_scmod -- <样本>` 端到端跑一遍。
- `git diff --stat 7bdab481 -- crates/dbpf crates/rw4 crates/sc-format crates/sc-properties src-tauri src` 输出为空。`7bdab481` 之后只有本文档的提交，不涉及这些路径，因此仍是有效基线。
- 默认 feature 消费者的依赖树仍为 43 个包且无新增包。

不在覆盖范围内：Linux CI 在 PR 上跑；crates.io 发布；游戏内验收。本计划不产生任何包字节或部署，没有可做游戏内验收的项目。

## 7. 风险

- `zip` 各大版本 API 有差异，按实际解析到的版本适配。
- 规划分支上孤立的 `tests/consumer/Cargo.lock` 在日后合并时会冲突，本计划不处理。

## 8. 审计对规划的修订项

建议在定稿规划时采纳。本计划按以下理解执行。

1. 规划 §2 的“现有基础”表缺 `openscp-sdk` 自身及其发布合同。
2. 同表缺三个既有基准：`src-tauri/src/game_launch/panel_preflight.rs` 的共享运行库唯一实例预检；`scripts/archive_test_package.py` 的实际能力，即哈希前缀不可变归档加 16 位十六进制台账，其 `deploy` 是就地覆写且不回读；Simoder schema 3 清单。
3. 规划 §4 只列了 `game-data` 一个逻辑目标，现实中应用部署写的是 `SimCityUserData/Packages`。
4. 规划 §4 的版本范围示例在现有代码里没有可继承的基础，面板运行库只是精确字符串比较。
5. 规划 §6 要求先梳理现有读写路径。结果是：保真路径为 `patch_maps` 与 `set_wind_direction`，有损路径为 `write_state`，`SLDelta*.mfs` 没有任何解析。

## 9. 后续事项

以下问题在审计中发现，不在本计划内。

- RW4 在 `crates/rw4/src/header.rs` 与 `crates/rw4/src/mesh.rs` 有四处按文件声明做无界预分配。
- `write_state` 有损重序列化已是公开 API，与保真补丁之间没有区分。
- `discover_save` 把损坏、不支持与缺失都折叠为 `None`，并会静默回退到更旧的存档。
- 现有部署在游戏运行时不阻断，替换也不是崩溃安全的。
