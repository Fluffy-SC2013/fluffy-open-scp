# openscp-sdk 0.3.4 发布记录（2026-12-08）

已发布到 crates.io。源码提交 `6ebf0789`，分支 `dev/native-sdk`。
本次未修改 Dawn 工作区、启动游戏或写入真实游戏目录。

| crate | 版本 | crates.io / 下载包 / 独立消费者锁文件 SHA-256 |
| --- | --- | --- |
| sc-argscript | 0.1.0 | `4e6388c904e3a37b48581644659b7caea60304c9a5eac48d6969d31054a016a7` |
| scmod-install | 0.2.2 | `979b0a930f1427e65eade77fe5aeb0da2ba1e69cf35413a6e3ebf74f0d6b2d72` |
| openscp-sdk | 0.3.4 | `cfb536446878d8c49a6b35b8238d4c09cf52a187c2dfaf10f8ca43894588f4f4` |

SCMOD 预构建运行依赖的实现来自 `2b54708f`。安装器识别
`org.openscp.bundled-runtime` version 1，验证并部署包内 EXE、baseline 与共享 UI，
保留事务回滚和 effective_executable 回执。缺少预构建依赖的旧运行包要求从 OpenSCP
重新导出，不在安装时构建。相同 UI provider 使用固定文件名复用。

SDK 同时包含本分支已完成的可选 ArgScript 门面和建筑身份索引，因此先行发布此前
尚未上架的 sc-argscript 0.1.0。消费者保持原有 features；需要 ArgScript 时启用
`argscript`。

## 验证

- 三个 crate 分别通过 cargo publish --dry-run；SDK 使用 --all-features。
- 三个 crate 的 all-features 测试及 doctest 合计 112 项通过。
- 独立 registry-only 调用方 3 项测试通过：新安装能力、ArgScript 宏规则链接、
  共享 UI 部署及重复安装单实例复用。
- 三个下载包的 SHA-256 与 crates.io checksum、消费者 Cargo.lock 一致；
  包内 .cargo_vcs_info.json 均对应发布源码提交。
- 发布锁文件提示 pin-project-lite 0.2.17 已撤回；独立消费者全新解析并通过测试。
- 游戏内运行验收未执行；这些结果仅证明静态接口、打包与安装行为。

Dawn 可将依赖更新为 `openscp-sdk = "=0.3.4"`，保留已有 features，通过统一
prepare_archive / install_archive_with_event 安装，并用 effective_executable 选择
已部署 EXE。具体 UI 提示与依赖管理继续在 Dawn 任务中处理。

日志、下载包与独立调用方：项目 tmp/sdk-release-034-20261208/。
机器可读记录：releases/native-sdk-0.3.4.json。
