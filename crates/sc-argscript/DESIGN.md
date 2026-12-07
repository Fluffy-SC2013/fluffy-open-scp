# ArgScript SDK 拆包设计（2026-12-07）

后续开发状态与真实语料验证见 [MIGRATION.md](MIGRATION.md)；本文保留初始拆包基线。

## 目标与本轮交付

唯一公共实现归属为 `crates/sc-argscript`，独立使用或通过 SDK 的可选
`argscript` feature 重导出。本轮完整抽取 rendering 分支现有 Rust 源码与测试，
不修改已验证算法；同时归集 Python 参考模型及其本地导入依赖、历史证据文档。
这完成能力的包归属与 SDK 接入，不表示 Python 全部能力已经移植成 Rust。

来源 rendering revision 见 research/provenance.json；每个 Python 快照保存原路径与
SHA-256。Rust src/tests 原样复制。SDK 分支是后续语言能力的开发归属；
应用分支整合时保留 SDK 包版本，删除重复实现，不合并两套解析算法。

## 分层与依赖

调用方向：宿主/编辑器/CLI → openscp_sdk::argscript → sc-argscript。
包内通用语言前端 → ER2 领域消费者；通用前端不得反向依赖领域语义。
当前公开路径保持不变，避免仅为目录调整破坏已有使用者；后续新增模块按下表扩展。

- 核心只消费文本、显式变量、命令处理器和 loader，返回结构化结果/错误。
- `parse_file` 是显式文件 I/O 便捷边界；loader 的权限、资源覆盖顺序和解码归宿主。
- DBPF/AEC 读取、目录扫描、编辑器 UI、工作台、Actions、游戏探针和部署不进入本包。
- Python 仅为离线迁移参考，不做 FFI、不启动子进程、不作为 SDK 的运行时后备。
- 不为容纳此包改动 SQLite、资源构建、写盘或已验证游戏配方。

## 全部能力归属与状态

| 能力 | 现有依据 | Rust 状态 / 后续位置 |
|---|---|---|
| 参数切分、括号、引号、重复选项 | lib.rs / argscript_syntax.py | 已有；保留入口 |
| 原始文本、CRLF、不连续来源映射 | argscript_syntax.py | 参数 spans 已有；无损文档/CST 待新增 syntax 模块 |
| 变量与命名空间 | variables.rs / argscript_variables.py | 已有子集；继续核对全局后备、provider 及大小写边界 |
| 宏、条件、include、来源链 | macros.rs/source.rs / argscript_preprocessor.py | 已有子集；目录栈、完整 meta 生命周期待迁移 |
| 命令注册、块查找、meta 栈、错误清理 | argscript_parser.py | 通用命令宿主接口待新增 parser 模块；source 现有回调保留 |
| 参数声明、选项消费、数组、转换路由 | argscript_argument_spec.py | 待新增 arguments/spec 模块；未知/未消费选项必须报错 |
| 原始整数读取、int32/uint32 与表达式 | argscript_numbers.py / argscript_expression.py | 待新增 numbers/expression 模块 |
| 浮点、向量、RGBA、舍入与函数分派 | argscript_real.py / argscript_functions.py | 待迁移；宿主 libm/x87 精度差异保持可见 |
| bool、match 与存在性函数 | conditions.rs / argscript_functions.py | Rust 只有现有 bool/match 子集；完整注册函数待迁移 |
| 多文件语料审计、严格/符号模式 | argscript_corpus_audit.py | 参考工具；Rust 后续提供显式分析模式，不猜外部常量 |
| unitRule/globalRule 与引用链接 | rules.rs | 已有；missing/ambiguous 不自动消解 |
| 资源操作、数量表达式、类型化 AST/校验 | unit_rule_frontend.py / unit_rule_domain.py | 待新增 er2 模块；只消费完成预处理的命令流 |
| AEB 字段/领域对照与资源解码桥 | unit_rule_domain_compare.py / unit_rule_resource_bridge.py | 独立离线验收工具，不能当作编码器 |
| ER2 → ERZ 编码、写包与回读 | 无完整受验实现 | 不在本轮公共能力中；以后必须单独设计与验收 |
| 编辑器语法着色 | src/components/ui/er2-language.ts | UI 适配留应用；以后消费 SDK token/诊断，不引入 TS 到 Rust |
| 静态指令与原生源码提取 | argscript_real_evidence.py / argscript_native_inventory.py | research 工具，不在 SDK 运行时执行 |

research/python 保留上述 Python 文件及其本地导入闭包（包括旧 H&V 辅助模块），
不把游戏专用辅助模块升级为 SDK 公共 API。历史工具含仓库相对路径和本机证据路径；
复制后不承诺其 CLI 默认目录可用，执行静态提取/真实语料审计需显式提供原始输入。
自包含 test_argscript_*.py 可从快照目录离线执行。

## 语义与诊断合同

1. 兼容依据优先级为目标游戏版本反编译/指令证据、已验证研究模型、开源 ArgScript。
   开源 C++ 可解释控制流，但不是游戏行为的唯一规范。表达式完整名称匹配与游戏前缀
   比较的差异、sqr/sqrt、浮点中间舍入都必须有定向用例，不能自动修正为常规语言语义。
2. 保留去注释 → meta 消费 → 变量替换 → 切参 → 分派 → 未消费选项检查的阶段。
   meta 消费的文本不能提前求值。所有处理器失败保留阶段和原始错误，不重试其它语义。
3. 未来诊断统一保留源文件、物理行、生成范围、原始片段、宏调用链与 include 链。
   现有生成文本偏移不能伪装为原始列。保留现有 Error 类型，新增转换适配而不隐式改义。
4. 分析模式允许显式的未解析符号；严格验证/编译不得接受它们。语法成功、领域有效、
   静态二进制一致、游戏运行通过分别记录，不能用前者替代后者。
5. loader、变量与命令回调由调用方提供；无全局可变解析状态。活动 include 环、展开
   深度与工作量限制属于宿主防护，不能冒充已证明的原生限制。失败不回滚已有回调。

## 后续迁移顺序与验收

1. 本轮：抽取现有 Rust，独立 crate/SDK 重导出/下游 smoke，保留全部原有 Rust 回归；
   验证无默认 feature、argscript 单独启用、与默认格式能力共存、无宿主依赖。
2. 数值与参数层：逐函数移植 Python 模型；整数先于实数，参数规范使用显式转换路由。
   原始读取与完整表达式入口分离。以相同输入对照 Python，同时保留原生证据用例；
   Python 一致只证明模型一致，浮点精度边界未闭合前不开放生产编码验收。
3. 通用命令宿主与预处理补齐：元命令栈、目录栈、全部已恢复内置命令及来源映射。
   覆盖嵌套、失败清理、缺失/权限 include、未知变量和未消费选项。
4. ER2 领域 AST/验证：迁移 unit_rule_frontend/domain；跨文件链接后再解析目标身份。
   使用现有 H&V 多入口语料和 authored fixtures 核对展开行、参数顺序、AST 与 AEB 字段。
5. 产品接入另行实施：由应用调用 SDK；编辑器保留无损文档，构建只消费严格验证结果。
   编码器、写包回读及用户游戏验收通过前不宣称完整 ER2 编译器。

本轮生产入口不迁移，因此无需构建/部署游戏包。回归范围为新包、SDK feature 与下游依赖；
Python 快照运行自包含测试，原生代码执行、真实游戏语料及游戏运行不计为本轮通过。

## 发布与合并

sc-argscript 暂定独立版本 0.1.0；openscp-sdk 的发布版本保持现状，本轮不发布 crates.io。
未来发布先发布 sc-argscript，再更新/发布 SDK 聚合包。research 被 Cargo exclude 排除；
包内 README 与设计保留，使直接使用源码或发布包的消费者都能看到兼容范围。
与 rendering 合并时以本包为唯一后续来源，现有 src/tests 同源文件应保持无语义差异。

## 本轮验证记录

- Rust 原有 27 项测试与 1 项 doctest 全通过；src/tests 与 rendering 抽取基线逐字节相同。
- SDK argscript 单 feature、默认 feature + argscript、无默认 feature 测试全通过。
- 独立 downstream consumer 启用 argscript：4 项测试通过。
- Python 参考快照 164 项测试全通过；30 个源文件 SHA-256 逐项验证通过。
- sc-argscript clippy（warnings deny）、SDK/新包 fmt 与 rustdoc（warnings deny）通过。
- Cargo normal dependency tree 只有 sc-argscript 自身；package 文件列表排除了 research。
- 未执行目标原生代码、真实游戏语料审计、游戏部署或运行；这些不是本轮抽包的验收范围。
