# CLI 执行宿主增量与验证 — 2026-12-06

本增量在 dev/native-sdk 的 fdb23898 之后增加独立 openscp-extension-host 及 SDK 可选 extension-host feature。
原 extensions feature 保持纯清单/计划库，不引入进程执行依赖。生产调用 prepare + execute；社区只提供原清单和已有工具。

影响范围：新增宿主、纯结果合同、SDK facade、独立消费者、SDK 检查脚本与 CI。既有默认 feature、安装器、游戏进程保护、资源编译/渲染、数据库及工作台持久图没有行为改动。
Report 提供插件/程序身份、原始退出码与日志、失败阶段、源诊断和产物校验身份。没有修改应用 Actions 或数据库；这些下游接线仍待后续增量。

验证完成：
- Windows x64 纯合同 12 项、CLI 宿主 13 项通过；真实原生程序完成授权→执行→stdout/stderr→结果→产物 SHA-256 闭环。
- Windows i686 CLI 宿主 13 项、独立 SDK 消费者 9 项通过。x64 独立消费者 9 项通过，含真实调用自身测试程序 --list。
- 宿主拒绝授权/提前取消时不创建任务目录；已有任务及授权后的目录冲突不覆盖。
- 超时/取消终止自有进程树，保留未知副作用语义；无关原生进程继续完成；共享宿主 clone 遵守并发上限。
- stdout/stderr 同时洪泛各 2 MiB，无死锁并保留限额内尾部和截断标记。
- 原始非零退出码不被结果文件覆盖；坏/缺失/重复键/过大/逃逸/部分缺失结果在结果阶段失败。
- Windows junction 产物、额度超限、程序内容变更、后台子进程保留管道均有回归检查。
- x64/i686 严格 Clippy 通过；Rustdoc -D warnings 及宿主 README 编译示例通过。
- 完整 python scripts/check_native_sdk.py 通过，含原格式/分发/存档/启动回归及新 feature 组合；组合消费者 82 个普通依赖，无 Tauri/SQLite 等应用依赖。
- 新增污染环境回归：即便父进程设置了 OPENSCP_RESULT_FILE，普通命令也不会继承其他任务的结果目的地；TMPDIR 与 TMP/TEMP 一并指向任务目录。
- 只启用纯 extensions 的 cargo tree 未出现 openscp-extension-host 或 process-wrap。

完整 SDK 日志位于 tmp/extensions-host-20261206/sdk-checks.log。既有 scmod-install revoke_generation dead_code 警告保留。
Linux/macOS 本机未实跑；Ubuntu CI 已配置，未推送所以本轮不宣称远端 CI 通过。

尚未覆盖：应用里的贡献入口、真实社区 CLI/Simoder MCP 接入、RPC、游戏内验收。没有部署、启动游戏、发布 registry 或推送。
原生进程监督不是沙箱；Unix 主动逃离进程组、宿主被强制杀死的回收和同用户恶意并发路径替换不在保证范围内，详见宿主 README。
