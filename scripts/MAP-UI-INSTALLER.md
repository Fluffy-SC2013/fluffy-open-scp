# 在 GPUI 验证包中复用 Dawn 的地图安装器

当前锁定的 `scmod-install 0.2.12` 早于 UI Fast 地图卡片合并修复。
发布包含该修复的 SDK 前，GPUI 打包和地图安装测试使用同一份 Cargo 配置。
配置仅用于编译，桌面应用运行时不依赖临时目录。

在仓库根目录用 PowerShell 执行以下命令。SDK 源码来自
`dev/native-sdk` 的固定提交，保持当前开发分支不变。

```powershell
$rev = "c7775aff8b3815e411d7c55446bface84bce0680"
$work = (New-Item -ItemType Directory "tmp/map-ui-$(Get-Date -Format yyyyMMdd)/$PID" -Force).FullName
$env:TMP = $env:TEMP = $env:TMPDIR = $work
$homeDir = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE/.cargo" }
$archive = Get-ChildItem "$homeDir/registry/cache/*/scmod-install-0.2.12.crate" | Select-Object -First 1
git archive --output="$work/installer.tar" $rev crates/scmod-install/src crates/openscp-sdk/examples/lens
tar -xf "$work/installer.tar" -C $work
Push-Location $work
try {
    python -B crates/openscp-sdk/examples/lens/stage_map_ui_installer.py $archive.FullName
    if ($LASTEXITCODE) { throw "SDK staging failed" }
} finally { Pop-Location }
$env:OPENSCP_INSTALLER_CARGO_CONFIG = "$work/ea97.toml"
python scripts/package_native_desktop.py --profile release
```

准备脚本核验原始 crate 的 SHA-256。沿用的文件名 `ea97.toml` 只指定安装器源码路径，
不会切换 Dawn 的运行库。相同环境变量也适用于 `scripts/run_lib_tests.py`。
更新锁定版本后，移除该变量即可使用新版本。
