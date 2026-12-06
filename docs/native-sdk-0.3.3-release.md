# openscp-sdk 0.3.3 发布记录（2026-12-06）

已发布到 crates.io，源码准备提交为 `4ccd2a42`（dev/native-sdk）。
本次未修改 Dawn、启动游戏或写入真实存档。

| crate | 版本 | crates.io / 已下载归档 SHA-256（两者一致） |
| --- | --- | --- |
| openscp-sdk | 0.3.3 | `4b02b053a42a4961b9e98226a4ac20a28da151067885c2742cf8f7a59831ee73` |
| openscp-extension | 0.1.0 | `c1c58201117ae7c9f3a1ddd949485ab2e34b9e0f936c70e69743e2cb39e8981a` |
| openscp-extension-host | 0.1.0 | `7e3de3059888e47fd65b94020a74da7a4f18da4d5a7807f98d08fad301f95eec` |

后两个库是 SDK 可选功能的必要 registry 依赖，按此顺序先行发布。没有使用 path/patch
替代 registry 消费验证。发布包文件清单已核对，仅包含库、文档、测试和声明的夹具。

## 验证

- 三个 crate 各自 `cargo publish --dry-run` 验证通过；SDK 使用 `--all-features`。
- 工作区三个包的 all-features 测试通过：51 项单测/集成测试、2 项 doctest。
- 独立、只有 registry 依赖的调用方通过 11 项身份上下文测试和 1 项可选扩展门面测试。
  其 Cargo.lock 中 SDK、扩展清单库及扩展宿主库均为 crates.io 来源，归档 checksum
  与 crates.io API 和下载缓存 SHA-256 一致。
- SDK 默认接口保留；存档上下文及本机版本分类均需显式接入。
- 发布使用的旧锁文件提示 pin-project-lite 0.2.17 已撤回；独立调用方全新解析为
  未撤回的 0.2.19，并通过上述测试。未靠本地补丁或被撤回依赖完成消费验证。

日志及独立调用方位于项目忽略目录 `tmp/sdk-release-033-20261206/`。

## Dawn 接入

将 SDK 版本固定到 `=0.3.3`，在保留已有 features 的基础上添加 `save-context`。
从已选游戏实例提供 EXE、SimCityData、Games 和启动 Options，构造
`openscp_sdk::save_context::Instance`。

用户本机约定的分类入口为 `resolve_local_edition`：

- `LocalEdition::Razor1911`：区域创建者名为 Razor1911 / 1911。
- `LocalEdition::Other`：其他有效名称，本机界面按约定显示“正版”。
- 未命名、损坏或冲突保持未知；匹配多个分组返回多候选，不合并。

使用返回的 Context 完成扫描、预览、定向安装及更新；不要继续遍历整个 Games 后合并。
城市启动计划仍需已验证配置或实际访问证据，仅有版本分类不足以验证当前运行账号。
只升级依赖版本不会替换 Dawn 原有扫描逻辑。

完整合同已经随 crate 分发：[SAVE_CONTEXT.md](../crates/openscp-sdk/SAVE_CONTEXT.md)。
