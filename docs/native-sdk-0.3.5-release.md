# openscp-sdk 0.3.5（2026-12-08）

已发布 openscp-sdk 0.3.5 与 scmod-install 0.2.3。源码提交 bd853c71。
修复原生大地图被隐式要求匹配 EXE 版本的问题：尺寸不是 EXE 依赖；无 EXE 的预构建 SCMOD 可以正常安装，共享 UI 仍随包携带。显式旧 EXE runtime 契约继续验证。

Dawn 更新 openscp-sdk 到 =0.3.5，保留已有 features；继续使用 archive_install 的统一安装入口，识别 bundled-runtime capability 1.1.0。无需安装时生成 Frontage EXE。

相关 SDK 测试实际执行 43 项通过；独立 crates.io-only 消费者成功安装旧金山与兰州真实 SCMOD（不提供 EXE）。下载包、注册表 checksum、消费者 Cargo.lock 校验和一致，包内源码提交一致。完整 SHA-256 见 releases/native-sdk-0.3.5.json。游戏未启动，游戏内验收未执行。

Fix: Native map packaging and installation no longer depend on a specific SimCity.exe version or hash. Shared UI remains bundled in one SCMOD.
