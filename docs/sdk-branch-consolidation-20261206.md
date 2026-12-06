# Native SDK 分支归并 — 2026-12-06

目标分支 `dev/native-sdk`，起点 `7d8b4fb7`，归并来源为 `dev/website` 及其已包含的 rendering SDK 更新。

按原顺序 cherry-pick（-x 保留来源）：b38d599f、8253bff3、e003d326、f9cb1346、376902b9、7cd838e3、0bdd1b4a、a4caebcb、90ee0d01、056ce46b、a1bd63f2。

保留 SDK 0.3.2、SCMOD/install 0.2.1、launch 0.1.3、protocol 0.1.1。rendering 的早期安装器导入已经存在于 native-sdk，按实际差异应用后续修复，不重复导入整个应用。

冲突处理：安装器使用新版通用优先级和更新事务；launch 使用原生安装目录隔离扫描，消除合并产生的重复模块声明；保留 native-sdk 独有的 sc-save 0.2.0 检查和资源导出能力；同步 LICENSE 和协议仓库信息。锁文件以 native-sdk 工作区为基础由 Cargo 更新。Tauri 和 probes 的混合提交变更不属于 SDK，本次恢复至归并前状态；游戏渲染和地图编辑器实现不引入。

归并后对 openscp-sdk、sc-launch、sc-protocol、scmod、scmod-install 与 website 的文件比较仅保留有意边界差异；基础格式库渲染/地图变更不作为本次 SDK 发布更新导入。

直接相关回归：sc-protocol、sc-launch、scmod、scmod-install lib/integration 测试全部通过，包括安装回滚、同 ID 更新、存档保护及协议边界。scmod-install 既有 revoke_generation dead_code 警告保留。未部署游戏，未发布 registry，未推送。
