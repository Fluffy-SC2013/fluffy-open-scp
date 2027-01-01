# GPUI 包与地图安装器

OpenSCP 使用 crates.io 上的 `openscp-sdk 0.4.0` 和 `scmod-install 0.2.13`。
地图卡片和 UI Fast 的合并逻辑已经随依赖发布。打包及测试时请去掉旧的
`OPENSCP_INSTALLER_CARGO_CONFIG` 临时覆盖，无需另行导出 Dawn 安装器源码。

在 Windows x64 上从仓库根目录运行以下命令。打包使用 Python 3.11 或更新版本、
Rust、PyInstaller 6 的 Windows 版本资源工具和 WiX 3.14。可用 `WIX_BIN` 指向 WiX 工具目录，默认查找 PATH 和本机的
`%LOCALAPPDATA%\tauri\WixTools314`。

```powershell
Remove-Item Env:OPENSCP_INSTALLER_CARGO_CONFIG -ErrorAction SilentlyContinue
python scripts/package_native_desktop.py --profile release --msi
```

脚本按 `crates/openscp-app/Cargo.toml` 的版本生成
`target/release/bundle/msi/OpenSCP_<版本>_x64_en-US.msi`，并回读内嵌文件校验哈希。
使用 `--msi zh-CN` 可生成简体中文安装包。
安装时沿用原 Windows 安装目录、升级标识、程序文件名和 `openscp-build.exe` 入口。
安装包只包含 GPUI 程序、同版命令行工具和内置资源。打包不会执行安装。

打包时只给 MSI 中两个程序的副本写入文件版本。发布前核对 MSI 文件表、
覆盖策略和快捷方式目标，并由 Windows Installer 检查安装计划。
升级后执行以下命令，检查实际安装路径、程序版本和两个快捷方式。

```powershell
./scripts/verify_native_msi.ps1 -Path <安装包路径> -Installed
```

Windows Installer 比较版本号的前三段，原有 beta 序号位于第四段。
WiX 的 `AllowSameVersionUpgrades` 允许从 `1.0.0.6` 升级到 `1.0.0.7`，
也允许同一前三段内的版本互相替换。请按 beta 序号确认升级方向。
