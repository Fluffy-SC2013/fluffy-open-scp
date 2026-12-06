# 同一 Mod ID 的更新契约 — 2026-12-06

实现仅位于OpenSCP。Dawn及其他宿主应调用公共SDK，不另写更新判定或撤包算法。
本轮没有操作Dawn仓库。scmod/scmod-install 0.2.1、openscp-sdk 0.3.2均已发布到crates.io，
下载包checksum与源码身份核对通过，见[发布回执](releases/native-sdk-0.3.2.json)。

```toml
openscp-sdk = { version = "0.3.2", default-features = false, features = ["distribution"] }
```

## 判定与事件

`distribution::update::{ModRevision, ModChange, ModInstallEvent, classify_change}`：

| 已安装记录与新包关系 | 事件 |
| --- | --- |
| 没有同ID记录 | Install |
| 同ID，版本或规范化清单内容改变 | Update |
| 同ID、同版本、规范化清单内容相同 | Unchanged |
| 将不同ID的旧/新修订提交给分类器 | mod_identity_mismatch |

规范化内容指纹包含文件摘要、路径、部署策略、依赖、图片与描述等清单内容，只忽略版本字段
（归一化为0.0.0）。归档先完整校验，文件内容变化会反映到清单摘要。相同版本的新内容也是更新；
仅版本改变同样是更新。已知内容指纹一致时，ZIP压缩或打包字节变化不产生假更新。
旧记录缺少规范化指纹时使用archive SHA-256兼容，`content_changed=None`表明内容差异未知。
版本降低仍被识别为更新，是否向用户提示由宿主决定，SDK不暗中制定降级政策。

## 宿主统一入口

```rust
use openscp_sdk::distribution::{
    Limits, OperationContext,
    update::ModInstallEvent,
    install::archive_install::{Targets, InstalledFile, prepare_archive, install_archive_with_event},
};
use std::path::Path;

fn install_or_update(
    archive: &Path,
    targets: &Targets,
    staging: &Path,
    persist_inventory: impl FnOnce(&ModInstallEvent, &[InstalledFile]) -> Result<(), String>,
) -> Result<ModInstallEvent, String> {
    let plan = prepare_archive(archive, targets, staging, &Limits::default(), &OperationContext::default())?;
    let event = plan.event().clone();
    install_archive_with_event(&plan, staging, persist_inventory)?;
    Ok(event) // 到这里后才通知UI成功
}
```

库存回调使用`event.current.id`执行upsert，以新版本/文件列表替换原记录；不要先卸载，
不要因ID已存在而拒绝新包。计划中的事件只是意图，不能在prepare成功时就发布“更新完成”。
旧`install_archive`签名保留，使用相同底层事务；需要事件时升级调用新入口。
SDK负责自己的安装文件、回执与能力文件回滚；宿主负责自身数据库/库存回调的原子性，
SDK不能撤销任意外部副作用。计划过期后应重新prepare，不能复用已成功提交的旧计划。
Unchanged也可能需要刷新归档SHA对应的回执/库存；不要将其直接当作文件健康检查或无条件跳过提交。

## 持久化与边界

- `.openscp/scmod/<ID摘要>.json`位置与v1格式保留，新增revision字段。旧记录自动兼容。
- 撤下不再需要且仅属于当前Mod的旧native文件。仍被另一Mod引用的文件保留；不删除用户改动的旧包。
- 写入前重验库存、旧文件和staging；其他Mod的依赖/可选依赖及双向冲突必须满足新版本。
- 原有地图运行程序、面板提供者、菜单卡片与写盘回读机制保留；只将进程保护换为SDK按目录判断。
- Mod更新不授权覆盖已游玩的存档。save-update继续要求选中身份及完整基线；new-save-import按既有策略
  在更新归档时创建新导入并保留旧城市。未变化归档遇到既有导入目录仍保留原有拒绝行为。
- Unchanged描述修订关系，不能代替文件健康检查；安装入口仍可以修复缺失native文件。
- 注册表上限4096条、每条4 MiB、总计64 MiB；无自动后台监听或跨宿主的全局并发锁。

## 验证

scmod 25项、installer内部5项及统一安装14项通过。覆盖事件、版本/内容/metadata变化、
ZIP重打包、旧回执、失败回滚、同ID单库存记录、共享文件、依赖、冲突、注册表变更、用户改包和混合存档。
SDK独立消费者仅导入SDK，x64/i686各7项通过，含完整安装→同版本内容更新，无卸载步骤。
SDK18组合及正常依赖准入通过；scmod严格Clippy通过。installer仍有既有dead-code/风格警告。

实际地图夹具回归已显式配置并运行（非环境缺失的空返回）：原生运行程序/共享UI部署、回读和失败回滚通过，
全部写入隔离的项目tmp。stock exe SHA-256 `2b0aff527baa3aa536aca6c68332c208d1dbd904695f0f985d17d56b128d48ab`；
SCMOD SHA-256 `021112dd70c165132ab0331a1bc6bcfa9e69ab7e3addd3a818b246826cf85054`。
日志位于`tmp/mod-update-20261206/`。没有启动游戏、修改真实安装包或执行真实Mod更新；
静态/文件事务通过不代表游戏内渲染、存档恢复或宿主UI接入已验收。

发布后纯crates.io消费者再次运行，x64/i686各7项通过，包含同版本内容更新的完整事务。
32位测试宿主首轮被Windows安装程序检测拦截（error740，测试未执行），补显式asInvoker清单后通过，
没有提升权限或修改SDK/游戏授权。SDK首次上传连接重置，经registry确认未接收后重试成功。
