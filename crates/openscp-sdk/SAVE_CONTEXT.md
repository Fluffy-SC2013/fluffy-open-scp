# SDK 存档身份上下文（0.3.3）

`Games` 根目录不是存档身份。多个安装可以共用它，但不能把所有顶层身份分组的区域
合并成一个实例的列表。分组是 16 位十六进制目录键，不当作账号 ID，也不按
“正版／离线版”、城市 creator.id、目录更新时间或仅有的 `-userID` 数值猜测。

## 统一入口

启用 `openscp-sdk` 的 `save-context` feature。宿主从所选实例的记录提供
`SimCity.exe`、SimCityData、Games 的实际绝对路径及 SDK `launch::Options`：

```rust,ignore
use openscp_sdk::{launch::Options, save_context::*};
let instance = Instance::new(&exe, &game_data, &games, Options {
    no_updates: true, user_id: selected_launch_user_id,
})?;
let result = instance.resolve(&verified_evidence)?;
match result {
    Resolution::Resolved(context) => {
        let catalog = context.scan(ScanLimits::default())?;
        // 把 catalog.regions 中的 City 句柄保留到预览/启动操作，不能仅保存 Box ID。
    }
    Resolution::Unknown { candidates, reason } => { /* 显示未知及候选，不扫描区域 */ }
    Resolution::Ambiguous { candidates } => { /* 请求实例绑定或补充证据，不合并 */ }
    Resolution::Conflict { candidates, reason } => { /* 拒绝旧绑定或冲突证据 */ }
}
```

没有身份依据时，即使目录下只有一个分组，也返回 Unknown。多个候选返回 Ambiguous。
来自另一可执行文件、SimCityData、Games 根或不同 launch user_id 的证据返回 Conflict。
绑定指向已不存在的分组返回 Unknown，绝不退回其它身份。

## 身份依据与可验证配置

`instance.evidence(GroupId::parse(group)?, source)` 把证据绑定到当前实例上下文。
来源可以是显式实例绑定、宿主已验证的用户配置，或实际游戏访问记录。
`VerifiedUserConfiguration` 必须带 `source` 路径和 `sha256`，即宿主确认目录映射时
使用的那份配置的精确字节哈希。SDK 在解析和后续操作前重新验证它；内容变化后旧上下文
失效。来源文件有 1 MiB 上限，链接/reparse 路径不跟随。

这不是通用原生账号配置解析器。当前没有足够证据把本机的
`0000000000000001`、`9a3b6720a2b84853`、`9a3b6720cd3c03da` 对应到具体账号。
宿主仍须验证“配置中的身份对应哪个目录”这一关系；不能把未核实的猜测标成配置证据。
显式选择分组只证明用户要求浏览这个分组，不证明游戏当前账号一定使用它。
仅有 ExplicitInstanceBinding 时允许该分组的浏览、预览和定向安装，但生成城市启动计划
返回 `save_context.identity_unverified`；必须补充已验证配置或实际访问证据。
账号切换、启动参数变化或会话证据变化时，宿主须重新解析上下文。

## 本机的 1911／其他版本策略

用户明确约定本机只按 1911 固定身份和其他命名身份分组时，宿主可以显式调用
`instance.resolve_local_edition(LocalEdition::Razor1911 | LocalEdition::Other, limits)`。
区域创建者名称 `Razor1911`（不区分大小写）或 `1911` 属于前者；其他非空名称属于后者，
界面可按本机约定将 Other 显示为“正版”。它不是通用授权验证，也不自动启用。

策略只读取区域根的 creator.screenName / creatorName，不拿城市名、拜访城市的创建者
或时间戳分类。空分组、缺少名称、矛盾名称、坏元数据保持未分类；匹配多个同类分组时
返回 Ambiguous，不合并。同一策略报告同时保留各候选的分类与诊断。
没有 misc/MetaData 的空目录或暂存目录不参与分类；存在 MetaData 但内容损坏时保留诊断。
它产生浏览/安装级绑定，仍不单独充当城市启动所需的原生会话身份验证。

## 下游共同使用同一 Context

| 能力 | 接口及约束 |
| --- | --- |
| 区域/城市列表 | `context.scan` 只读已选分组下的区域 MetaData，不按 creator.id 再猜身份；坏文件以 issues 返回 |
| 城市预览 | `context.preview_city` 只取该句柄区域/slot 的最新快照，校验文件名、快照 header 和 metadata 绑定 |
| 启动城市 | `context.launch_city` 要求配置/实际访问证据，校验区域/城市身份仍存在，再生成同一 EXE、同一 user_id 的 LoadBox 计划；不启动游戏 |
| 新存档导入 | `context.prepare_install` 把 SDK Targets.saves 限制到 `Games/<group>` |
| 存档更新 | 更新目录必须仍在该分组内；已有 region/city identity、完整指纹和提交前复核继续生效 |
| 安装提交 | scoped plan 的 `install` / `install_with_event` 再检查配置和路径；保留原有事件、回滚与宿主库存回调 |

City 句柄携带私有实例/分组/区域身份，不能仅凭另一个实例里相同的 Box ID 跨上下文
预览或生成启动计划。元数据的区域身份改变后，旧句柄也失效。路径不允许跨分组链接。

旧的 `save`、`launch`、`distribution::install` 底层接口保留兼容；它们不自动获得
身份隔离，宿主应切换到本 Context 入口，避免继续用全局 Games 扫描器。
本次不修改 Dawn、不部署游戏、不改写真实存档，也不声称导入后的存档已获游戏内验收。

## 已有城市的内容预检

宿主在已验证可用的安装上按实际加载顺序生成 `ContentPlan`。每条记录包含 TGI、
解码内容的 SHA-256 及来源（磁盘或内存）。同时记录配方和提供者的确切版本。
调用 `Context::capture_content_lock`，在存档之外按城市保管返回的可信摘要。
不能用待安装的 Mod 反推旧存档的基线。完整记录包含本机路径，不随 Mod 分发。

启动前，在安装内容保持稳定的条件下调用 `Context::preflight_content` 并传入
`Activation::BeforeLaunch`。仅使用它返回的启动计划。缺失基线、换序、重复资源
或身份变化都应停止激活。运行中传入 `Activation::Running` 和本次会话的实际摘要。
返回 `None` 代表无需操作，不能据此重新挂载资源。旧的 `launch_city` 调用仍只校验城市身份。

## 验证

`crates/openscp-sdk/tests/save_context.rs` 覆盖三个分组共享 Games、证据冲突、缺失身份、
同 Box ID 的身份隔离、预览与启动、配置失效、坏元数据、枚举上限、链接防护、
分组内导入/更新、跨组更新拒绝、基线变动和安装回滚。
