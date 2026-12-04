# Rust 本地预编译器的跨文件验证

英雄与恶棍 DLC 的两个入口分别读取了调参、宏和规则文件。本轮用 Rust 的 `parse_with_loader` 从每个入口独立解析，再用 Python 的 `argscript_corpus_audit.attempt` 读取同一组文本。文件解析器采用既有语料审计的显式文件名绑定，按 UTF-8 原文保留换行。提取文件的实例 ID 与 include 中的逻辑文件名之间的对应方法见[语料报告](argscript-functions-corpus-20261129.md)。

| 入口实例 | 输出领域命令行 | 核对项 |
|---|---:|---|
| 8F06F716 | 2155 | 逻辑文件名、原文物理行号、按顺序排列的全部参数值 |
| F6ED959D | 132 | 同上 |

两组结果均逐行相符。运行时向两个解析器传入相同的八个符号时间绑定，保留引用的原名。去掉绑定后，第一入口第 44 行引入 `HeroVillainRules.er2`，Rust 在子文件第 5 行报告缺少 `ThirtyGameMinutes`。符号模式适合检查命令展开，严格模式仍需要这些绑定的真实定义。

### 包含文件与宏的来源

调用者可向 `parse_with_loader` 提供源码映射，或用 `parse_file` 从磁盘读取。子文件共享变量和宏表。宏体内的相对 include 从执行该宏的文件目录解析。诊断分别记录当前命令的文件和行号、宏调用位置、以及进入当前文件的 include 语句位置。重复包含已经返回的文件会重新执行；遇到活动文件环或超过本地深度上限时报错。

普通 include 报告读取错误。可选的 `sinclude` 遇到缺失文件时继续执行，遇到文件内容解析失败或 I/O 权限错误时保留错误。根路径和 UNC 的原生判定、`pushDir`/`popDir` 仍待接入。当前语料核验范围是静态预编译输出，领域引用链接、二进制生成及游戏行为各有独立的验证环节。

本地入口和回归用例见 [source.rs](../../crates/sc-argscript/src/source.rs) 与 [includes.rs](../../crates/sc-argscript/tests/includes.rs)。
