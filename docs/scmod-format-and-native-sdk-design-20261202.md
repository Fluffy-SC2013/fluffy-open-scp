# SCMOD v1 格式与 Rust Native SDK 设计

日期：2026-12-02。状态：待实现的规范设计，不表示构建器、设置或 SDK 已接入。

本设计承接 [11 月 29 日规划](scmod-distribution-and-save-sdk-plan-20261129.md)，将其中待定的容器、命名、配置与基础 API 收敛为可实施合同。冲突处以本文为后续实现依据；旧规划中的存档、渲染、部署隔离约束继续有效。

## 1. 产品决定与范围

- 道路、建筑、地图等正常项目构建默认交付 `.scmod`。用户可在全局设置关闭，也可在项目已有 Settings tab 单独覆盖。
- 无论是否封装，最终发布的每个原生 DBPF 包统一命名为 `OpenSCP_<hash>.package`。正确扩展名为 `.package`，不采用请求中笔误的 `.pakcage`。
- `hash` 是该文件最终存储字节的完整 SHA-256，64 位小写十六进制；不使用输入指纹、工程 ID、TGI、build_hash 或截断值。
- 开启：一个或多个原生包、存档文件及发布版 `package.json` 封装成一个压缩的 `.scmod`；关闭：交付同一组原生文件及发布清单，不生成 `.scmod`。
- `.scmod` 是采用 ZIP 编码的二进制分发容器。游戏继续读取安装后的原生文件；识别、检查与安装由 SDK 和宿主完成。
- 本次交付为现状调查和设计文档。命名变更、UI、容器实现、安装器属于下文的实施阶段；本文不改构建行为或部署游戏文件。

## 2. 当前构建事实与影响范围

调查基线：`dev/rendering-optimisation`，HEAD `abdad183`，2026-12-02 工作区另有未提交的地图编辑修改。本调查读取当前文件；不覆盖这些修改。

| 路径 | 当前行为与证据 | 接入要求 |
|---|---|---|
| Actions 分发 | `src-tauri/src/build_queue.rs` 的执行分支选择地图、地图资源、道路或建筑构建；`result_summary` 记录单个 path/sha256 | 在原生构建成功之后统一 finalize，不再增加另一套编译入口 |
| 建筑 | `asset_build_m1/package.rs` 的 `M1BuildResult` 是单包结果；`package_relative_name` 使用 `packages/<outputs.package>`；缓存保留 package_relative、build_hash、sha256 | 编译缓存继续服务原生构建，新增发布产物列表；不能把原来的 path 偷换成 ZIP |
| 建筑默认与模板 | `asset_build_m0/layout.rs` 样本使用 `asset.package`；`asset_build_m1/schema_discovery.rs` 生成 `000_OpenSCP_<name>.package`；`plan.rs` 验证可移植输出名称 | 现有 schema 名称作为旧内部路径读取，正常发布统一内容命名 |
| 道路 | `src-tauri/src/road_asset.rs` 的 build 将回读通过的字节写至 `.build/<sha256>/road.package` | 收集回读成功的最终包，逐字节导出统一名称 |
| 地图 | `mod_flow.rs` 的 build 用 output 节点 `config.file`；默认节点是 `mod.package`，产物在 `build/<摘要前16位>/`，build.json 另记录 shared_ui | 不能只遍历 package 后缀；显式区分主包、共享 UI、输入与中间文件 |
| 地图 Actions | `mod_flow_map.rs::build_saved` 将地图结果适配成 M1BuildResult | 此适配点返回原生结果，统一层再封装 |
| 地图资源 | `map_resources.rs` 会输出资源 overlay，也会通过 `save_copy::Snapshot::export` 输出存档目录 | 使用文件族类型，不能当作单个 package 处理 |
| 已知名称约束 | `map_resources.rs` 使用 `000_0_Map` 前缀，使资源优先于 LauncherTweak 注册 | 发布命名和游戏安装名称分离，禁止未经验证直接改部署排序 |
| 共享面板 | `asset_build_m1/panel/manifest.rs` 提供工程依赖；M1BuildResult 只有 requires_panel_runtime 标记 | 转换为明确 ID 与版本范围；布尔值不能作为依赖解析完成的证据 |
| 工程与设置 | `mod_flow.rs` 管理工程 package.json；`ProjectRepoSettingsTab.vue` 已有项目设置页；全局页是 `src/pages/settings/index.vue` | 复用现有入口，新增发布字段；不是新增一套项目设置页面 |
| Native SDK | 当前 workspace 无 openscp-sdk 源码；`dev/native-sdk` 有 openscp-sdk 和 package/properties/rw4 features | 先选择 SDK 集成基线，不能假定本分支已具备其 API；不覆盖两分支已有底层差异 |

目前未发现 `.scmod` 的实际读写实现。旧文档的资源索引、依赖解析和安装事务仍属规划。存档目录 fingerprint 是文件族摘要，不能冒充某个 EGB 或容器的字节摘要。

下游必须同时追踪：原生缓存、build.json/queue job JSON、Actions 下载、项目 Code 产物浏览、运行捕获读取的实际 DBPF 路径、共享面板部署预检、归档脚本与 MANIFEST。只改文件名或只修改下载按钮都不足以接入完成。

## 3. 文件命名、身份与安装名称

| 对象 | v1 规则 |
|---|---|
| 原生包发布名 | `OpenSCP_<package_sha256>.package` |
| 外层容器名 | `OpenSCP_<archive_sha256>.scmod`，摘要在容器关闭并回读后计算，随后改名 |
| 模组身份 | `id`，例如 `org.example.harbor-road`；不随改名、版本更新或字节变化而改变 |
| 模组版本 | 严格 SemVer 2.0；与容器 format_version、SDK 版本分离 |
| 存档文件 | 保留文件族内相对路径和原名，不批量改成 hash.egb |
| 安装名称 | 正常包沿用发布名；存在已验证加载名称约束的包，由受支持的命名策略产生安装别名 |

相同字节可以物理去重，但不能因此合并不同模组身份或所有权。SHA-256 碰撞检查仍比较长度和实际字节；同名目标内容不同必须失败。

发布的哈希包名不能证明加载顺序。清单仅可选择 SDK 已注册的 `naming_policy`，例如 `content-addressed` 或版本化的 `openscp.map-resource-priority-v1`；不接受作者给出任意安装路径。后者由宿主安装适配器映射为既有验证过的前缀，计划和库存同时记录发布名、安装名与相同文件哈希。无法证明等价加载顺序时返回 `install_order_unverified`，不能宣称改名后行为等价。

裸文件模式的清单也保留此信息；用户直接将哈希包拷入游戏目录不会执行安装名称适配，不能保证上述 overlay 优先级。实现阶段必须针对有此前缀约束的地图提供明确提示并完成实际加载验证。

## 4. 配置与 UI 合同

全局偏好：`distribution.scmod_enabled: boolean`，缺省 `true`。由应用配置适配器保存到应用受管配置目录的 `distribution.json`，原子写入；不改 SQLite 位置、启动迁移或权限。SDK 不自行发现配置路径。

工程 package.json 新增：

```json
{
  "distribution": {
    "scmod": "inherit",
    "id": "org.example.harbor-road",
    "version": "1.0.0"
  }
}
```

`scmod` 取 `inherit | enabled | disabled`，旧工程缺字段等同 inherit。显式非法值报错，不能退回默认值。有效值优先级：项目显式覆盖 → 全局偏好 → true。项目可在全局关闭时显式开启。ID 在工程首次发布前确定并持久化；不得每次构建随机生成。已有非法版本保留编辑状态并报发布错误，不偷偷改成 0.1.0。

- 全局使用共享 Switch：“打包为 .scmod / Package as .scmod”。
- 项目 Settings 使用“跟随全局设置 / Use global setting” Switch；关闭继承后显示“打包为 .scmod” Switch。
- 展示当前有效结果及来源；关闭时说明“导出原生文件和发布清单 / Export native files and distribution manifest”。
- 所有标签、帮助、错误、无障碍名称进入 zh-CN/en-US i18n；切语言立即刷新；不使用 checkbox 表达上述开关。
- 入队时冻结有效配置与保存的工程 revision；修改设置只影响后续任务。finalize 前核对工程/输入未漂移。

不引入临时 Actions 编译图、不把原始 schema 提交入口开放给 Actions。关闭封装也不能绕过原生包写盘回读和现有闸门。

## 5. ZIP 编码与容器布局

```text
OpenSCP_<archive_sha256>.scmod
├── package.json
├── payload/packages/OpenSCP_<package_sha256>.package
├── payload/saves/<family-id>/...原始相对文件路径...
├── metadata/resources.json
├── assets/icon.png
├── assets/cover.png
└── bundled/org.openscp.panel-runtime/1.0.0.scmod   # 可选的独立依赖
```

v1 使用标准 ZIP/ZIP64（文件偏移、大小超过 ZIP32 时开启 ZIP64），无自定义前导头、无加密、无分卷。写入器固定使用 Deflate level 6；读取器仅接受 Store、Deflate，其他算法返回 unsupported_compression。魔数、中央目录与条目结构共同校验，不能仅凭扩展名认定格式。

根目录必须恰好有一个 UTF-8 `package.json`；根清单拒绝 UTF-8 BOM、重复 JSON key，最大 1 MiB。所有文件都必须在 files 中列出，唯独根清单不自列；不写目录条目。未知目录/文件不作为可执行内容，也不静默忽略：v1 清单未声明条目直接拒绝。

可复现写入配置：根清单先写，其余条目按 UTF-8 路径字节排序；固定 DOS 时间为 1980-01-01，固定普通文件权限 0644，关闭平台附加时间、注释和可变 extra fields，保留必需 ZIP64 字段。JSON 输出 UTF-8、LF、按键递归排序、无多余空格；整数禁止浮点代用。数组按 schema 指定键排序。相同输入在同一 writer profile 下产生相同容器字节；跨压缩库版本不承诺相同摘要，profile 必须进入构建台账。读者不以压缩器版本作为接受条件。

没有容器自哈希字段：根清单包含每个文件的摘要，外层摘要由文件名、下载目录或安装库存记录。清单元数据变化可改变 scmod 哈希，但不改变任何 package 的字节摘要。文件名是提示，读取器重新计算并校验；重命名的合法容器依然可以读取。

## 6. 发布清单合同

工程 package.json 不直接拷贝进入容器。通过明确 allowlist 转换为 `format: openscp.distribution` 的发布清单，避免公开源路径、内部图、原版素材来源、本机用户名和绝对路径。

下例是结构示例；摘要与大小为占位数据，不能当作可安装 fixture。

```json
{
  "format": "openscp.distribution",
  "format_version": 1,
  "id": "org.example.harbor-road",
  "version": "1.0.0",
  "name": {"zh-CN": "港湾道路", "en-US": "Harbor Road"},
  "authors": [{"name": "Example"}],
  "license": "MIT",
  "content_kinds": ["road"],
  "runtime": {
    "game": {
      "id": "simcity-2013",
      "platforms": ["windows-x86"],
      "build_ids": ["example-retail-build"],
      "required_products": ["base"]
    },
    "requires": [],
    "optional": [],
    "conflicts": []
  },
  "files": [{
    "path": "payload/packages/OpenSCP_<64-lowercase-hex>.package",
    "sha256": "<64-lowercase-hex>",
    "size": 123456,
    "kind": "dbpf-package",
    "role": "road-main",
    "target": "game-data",
    "install_policy": "resource-deploy",
    "naming_policy": "content-addressed"
  }, {
    "path": "metadata/resources.json",
    "sha256": "<64-lowercase-hex>",
    "size": 1024,
    "kind": "resource-index",
    "role": "resource-index",
    "target": "none"
  }],
  "save_families": [],
  "resource_index": "metadata/resources.json",
  "extensions": {}
}
```

必需：format、format_version、id、version、至少一个 name 翻译、content_kinds、runtime、files。图标、封面、README、嵌入依赖同样逐文件声明大小和 SHA-256；这些文件不直接部署到游戏。game-data 文件必须给出 install_policy 和 naming_policy；save-family 文件必须给出 family_id，安装策略由对应 save_families 项决定；none 文件禁止声明部署策略。

ID：小写 ASCII 命名空间，2–128 字符，至少一个点；每段以字母开头，只含字母数字和单连字符，不能以连字符结尾。ID 的域名形态不证明发布者拥有该域名。name 可回退 en-US、其他已有语言、id。

kind 取 `dbpf-package | egb | save-metadata | save-delta | image | text | resource-index | bundled-scmod | opaque`。role 是受注册的用途标识；content_kinds 可包含 building、road、map、save、runtime、mixed。target 仅 `game-data | save-family | none`。未知类型可检查和保留；未知部署策略、必要功能或格式版本必须拒绝安装，不降级成随意复制。

未知顶层字段拒绝，扩展数据仅放入以命名空间为键的 extensions；行为相关扩展必须同时在 `required_features` 声明。v1 reader 不认识其中任一 feature 时返回 unsupported_feature；纯展示扩展可以忽略。未来不兼容清单增加 format_version，不复用字段改含义。

## 7. 版本、游戏适配与依赖

模组版本使用 SemVer；版本范围采用明确受限语法：`=1.2.3`、`>=1.0.0 <2.0.0`，空格为 AND，`||` 为 OR。不接受 Maven 方括号、隐式裸版本、通配符或混用语法。预发布版本仅匹配显式含预发布比较项的范围。实现集中于 SDK，不能由 UI 分别解释。

build metadata 不参与 SemVer 排序，但精确发布身份保留完整版本字符串。同 ID/同版本/不同 manifest 或文件字节为 `release_identity_mismatch`；即便仅 build metadata 不同，求解器也不能随机在同优先级候选中选择，需按锁定记录或报告歧义。

requires/optional/conflicts 的项统一为 `{id, version}`，version 是上述范围：

- requires：缺失或范围不满足，安装计划失败。
- optional：缺失允许；已经选择/安装却不满足范围时报告不兼容，不暗中卸载它。
- conflicts：匹配即阻断；双方任一声明成立都阻断。
- 同一安装 profile 每 ID 仅选一个版本；全图联合求解，候选排序确定；环返回具体依赖链，v1 拒绝环。
- 工程内部节点依赖、原版源 package 和模型素材不是运行依赖；转换不明的必需项直接阻断发布。

共享 Uni Panel 是独立 ID，不能把 requires_panel_runtime=true 转成虚构版本。发布适配器必须从实际运行库清单取得 ID、版本、需要时的精确摘要。无法映射时返回 runtime_dependency_unresolved。

嵌入依赖位于 bundled，具有独立清单和归属，外层 files 声明其摘要，同时 runtime.requires 引用其 ID/范围。只允许一层嵌入，子容器禁止再 bundled；独立校验全部字节，共享总预算。它只是求解候选，不自动获得强制安装权；本地已有匹配且字节一致的版本复用，不重复落盘。

游戏版本不强行解释为 SemVer。SDK 输入 `GameEnvironment`，包含游戏 ID、平台、构建 ID、产品/DLC 与检测证据。build_ids 是允许的精确构建集合，由宿主识别器提供映射；可选 known binary hashes 为额外证据。首版发布必须有至少一个已知目标构建，禁止默认 `*`。

匹配状态为 compatible、incompatible、unknown。未知 exe/build 或无法确认产品状态返回 unknown 并停止普通安装；作者声明兼容不等于实机验收。每个内嵌依赖也要检查环境。联网检测、版本目录、启动器自身更新不属于容器 codec。

## 8. 资源索引、冲突与关联扫描

`metadata/resources.json` 是加速索引，绑定每个最终 package 的完整字节摘要；由 SDK 重新读取 DBPF 后生成。记录 package path、TGI、存储大小、解码 payload SHA-256。v1 当前 DBPF 路径使用三个 u32，文本为三个 8 位大写十六进制段；高位非零的 64 位 instance 必须明确报不支持，不能截断。

同一包内重复 TGI 不能用 map 悄悄覆盖：保留 entry ordinal 和来源并报告歧义。跨包同 TGI/同解码摘要为 identical-resource，不同摘要为 resource-overlap；不自动称为行为冲突或推断谁生效。解码预算不足返回 incomplete，不能报告“没有冲突”。索引字段不符即拒绝该索引并重扫；安装前必须有实际内容验证结果，不能信任作者索引。

关联扫描分三层输出：作者声明的 MOD 依赖；实际 DBPF 可解析的引用 TGI；已知语义扫描器识别的面板/材质/模型/地图关联。引用缺失只在明确的扫描范围和游戏基包集合下成立；动态引用或未知类型返回未覆盖，不自动补写清单依赖。报告携带扫描器版本、覆盖范围、源文件摘要及证据 TGI。

声明冲突、文件碰撞、资源重叠、PROP 字段争用、共享面板能力争用、存档依赖风险分别返回，不压成一个布尔结果。加载顺序只有在宿主提供已验证合同后参与计算。

## 9. 存档与已安装扫描

save_families 的每项包含 family_id、成员 files 路径、region/city 身份（未识别可明确 unknown）、导入策略、必要游戏构建和模组锁定摘要。保留 EGB、delta、misc/MetaData 等原始相对关系；单个 EGB 不自动等同完整城市。

`new-save-import` 与 `save-update` 分开；更新还要求目标身份和基线 fingerprint。v1 codec 可以携带这些内容，但未实现并验证对应 handler 前安装器返回 unsupported_install_policy，不能只把文件复制到猜测目录。修改/编码 EGB 继续属于存档 SDK，不放进 ZIP writer。

启动器扫描同时区分：

1. SDK 库存管理的文件：核对实际安装路径、完整摘要、所有者 ID/version、共享引用和锁定依赖。
2. 未登记的裸 package：计算摘要和资源索引，标记 unmanaged；不能从 hash 文件名推断 MOD ID 或版本。
3. 库存文件缺失、手动修改、同版本异字节：分别报告 missing、modified、identity-mismatch。

库存由宿主指定位置与存储适配器，不复用 OpenSCP 编辑项目数据库；持有具体安装名、原始发布名、精确版本、来源、文件摘要、环境证据与计划 ID。卸载只处理仍匹配预期摘要且归该 MOD 所有的文件，共享依赖按引用保留，本地修改需显式处理。

改变包集合前检查运行中游戏和存档关联。健康样本所依赖的测试包集合不能因新容器自动改变；历史存档关联未知时报告 unknown 并阻断自动安装。不得创建测试存档备份，不启动游戏。现阶段实际部署仍通过 archive_test_package.py 与 MANIFEST；新安装器达到同等归档/哈希/唯一实例合同前不接管。

## 10. 统一发布流水线

```text
保存的工程 + 配置快照
  → 现有 validate / compile / package-write / readback
  → 收集 VerifiedNativeArtifact[]（包括明确声明的附属文件/存档族）
  → 计算最终字节摘要，发布副本改名 OpenSCP_<hash>.package
  → 转换运行要求，生成资源索引与发布 package.json
  → scmod 开启：ZIP → 关闭文件 → 重开逐文件校验 → 容器摘要 → 原子发布
  → scmod 关闭：同一 release 文件集合 → 全部校验 → 原子发布目录
  → 写发布结果和台账，Actions 才进入最终成功
```

新增应用层 `distribution_finalize` 模块，原生构建器只需增加显式产物适配器，不改已验证材料、渲染、行为或地图编码分支。发布目录建议 `.build/releases/<release-key>/`，其中 release-key 来自有效发布清单与文件摘要列表，不含本机路径；地图原有 build/ 和建筑 .build/ 缓存不强行迁移。

原生构建命中缓存后仍执行发布步骤或验证发布缓存。发布 key 必须包含格式版本、有效配置、发布元数据、文件摘要、writer profile；开关变化不能重新使用错误的最终文件。原生缓存摘要和发布摘要分别记录。

内部原生路径可以保留旧名称以保护缓存和旧消费者；对外可下载的发布包仅采用统一名称。旧工程 outputs.package/config.file 的名称不再决定正常发布名，不修改原节点或包字节。禁止扫描整个 build/ 并打包：会误收原版包、旧迭代、临时文件或独立运行库。收集器仅接受该次构建显式产物。

新增发布结果（概念 DTO）：

```text
ReleaseResult {
  native_artifacts: [{id, path, sha256, kind, role, owner, install_policy}],
  distribution: {mode, path, sha256?, manifest_sha256, files},
  config_snapshot, project_revision, diagnostics, stages
}
```

旧 M1BuildResult.path/sha256 在过渡期继续指原生主包，runtime capture/DBPF reader 只从 native_artifacts 选择，不解析 `.scmod` 为 DBPF。Actions 下载使用 distribution。裸目录没有“文件 SHA-256”，应展示逐文件摘要与 manifest_sha256，不复用存档 fingerprint 或 package hash 冒充。

新增阶段 `distribution::collect / manifest / scan / write / verify / publish`。原生包成功但封装失败时任务整体失败，保留成功的原生结果与原始封装错误；不能将 .package 回退下载伪装成 .scmod 成功。取消/磁盘不足/文件占用均不发布半个最终文件，重试不重新编译已核验的原生缓存。

## 11. Rust 基础设施边界与 API

建议新增独立 `crates/scmod`，由未来 `openscp-sdk` 的 `distribution` feature 重新导出；不要求消费者引用 Tauri、Vue、SQLite、工作区 AppState 或游戏安装目录。

| 模块 | 责任 |
|---|---|
| manifest / version | 强类型 schema、格式升级判定、ID 与依赖范围校验 |
| path / limits | 跨平台条目安全规则、统一预算与取消 |
| reader / writer | 有限额 ZIP 读取、确定性流式写入、摘要和完整性 |
| artifact / index | 原生产物描述；可选 DBPF 资源扫描适配 |
| resolve / compatibility | 接收外部候选/环境/库存快照，纯函数生成诊断与选择 |
| diagnostics | 稳定错误码、阶段、文件/TGI/预期/实际/来源 |

安装计划和事务建议放独立 `scmod-install` 或 SDK install feature，避免基础 reader 获得修改游戏目录的能力；存档 handler 属 save SDK。二者均由宿主显式提供路径和能力，不在读取容器时执行安装或代码。

接口草案，非已存在或可直接编译的 API：

```rust
pub fn read_manifest<R: Read + Seek>(source: &mut R, limits: &Limits)
    -> Result<ManifestSummary, ScmodError>;
pub fn verify<R: Read + Seek>(source: R, options: &VerifyOptions,
    context: &OperationContext) -> Result<VerifiedArchive<R>, ScmodError>;
pub fn write<W: Write + Seek>(target: W, spec: &ReleaseSpec,
    sources: &mut dyn ArtifactSource, context: &OperationContext)
    -> Result<WriteReport, ScmodError>;
pub fn resolve(manifest: &Manifest, candidates: &CandidateSet,
    installed: &InventorySnapshot, game: &GameEnvironment)
    -> Result<Resolution, ScmodError>;
```

read_manifest 仅是预览，返回明确 unverified 状态；只有 verify 产生 VerifiedArchive，其校验标记不可由调用方任意构造。ArtifactSource 打开每个声明文件的流，writer 边读边 hash 并与声明核对，不依赖整个 payload 常驻内存。VerifyOptions 可选择 metadata-only 或 full，但 metadata-only 不能传给安装。

write 的目标允许仅 Write + Seek，WriteReport 因而只返回逐文件摘要、清单摘要和写入统计；外层 archive_sha256 必须由宿主在关闭后重新打开读取计算，或由另一个接收 Read + Write + Seek 的便利函数完成，不能对 ZIP 的 seek 回写顺序直接累加哈希冒充最终文件摘要。路径版本的便利 API 必须显式接收受管 staging_root。

VerifiedArchive 需维持被验证源句柄并在提取时再核验哈希，处理同路径文件被替换或原地写入的情况。SDK 不把可变 path 当作完整性凭证。计划绑定 manifest、容器摘要、库存 generation、目标基线及环境；执行前重新核对所有前置条件。

错误结构含 code、phase、path、entry ordinal、source MOD/TGI、expected/actual 和 cause；UI 根据 code 翻译。未知状态不抛弃证据。进度和取消通过宿主注入的 context；callback 不得偷偷控制编译分支。

feature 建议：基础 manifest/archive；可选 resource-index（dbpf/sc-properties）、resolve；umbrella 的 distribution 不默认拉入 install、网络或运行期注入。同步核心可由宿主放进工作线程；不强制 Tokio。依赖候选 zip/flate2/sha2/serde/serde_json/semver/thiserror，实际版本与 Rust MSRV 在 SDK 基线合流时锁定并做消费者依赖树检查。

安装器执行阶段采用同卷受管暂存、逐文件校验、持久事务日志和可恢复逐步提交。多文件 rename 不是整体原子事务。崩溃恢复核对实际摘要后幂等继续或撤销；保存恢复暂存不等同复制城市备份。并发操作按安装 profile 锁定，锁过期不能仅凭时间强行抢占。

## 12. 输入安全与资源预算

v1 默认限额：100,000 个文件、单文件 8 GiB、总解压 32 GiB、清单 1 MiB、资源索引 64 MiB、单条目压缩比 200:1、嵌入深度 1。压缩比只对解压大小超过 1 MiB 的条目执行。超限明确失败；宿主可显式提高限额，但写入器必须按目标 profile 预检自身输出，不能产出默认 reader 无法读取的容器。32 位宿主需给出更小预算并使用 u64 大小及 checked conversion，不一次分配声明大小。

路径必须为规范的 UTF-8 相对路径，仅 `/` 分隔；拒绝空段、`.`、`..`、反斜杠、盘符/UNC/绝对路径、NUL/control、Windows 保留名、冒号 ADS、尾部点/空格。限制单路径 240 字节及段长 120 字节。按 Unicode NFC 后大小写折叠检查碰撞，并检查 file/parent 冲突；写入器同样执行。符号链接、硬链接、设备节点、加密项、重叠数据区、重复条目和中央/本地头不一致一律拒绝。

安全解压需要受管根目录、不跟随目标树中的链接/重解析点、逐级检查，并在写入时维持目录边界；仅字符串 safe_path 不够。哈希针对实际解压字节，ZIP CRC 仅作附加检查；流式计数防止伪造大小和 ZIP bomb。共享总预算包含嵌入依赖，不因递归重置。

签名不属于 v1 必需字段，内容哈希只证明完整性。未来签名使用独立可信发布者合同和规范化签名范围，不给当前 ID/域名或 HTTPS 下载来源自动加“可信”标签。v1 不支持任意安装脚本、下载执行和嵌入原生代码激活。

本仓库所有实现测试、日志、探针和暂存一律放 `tmp/scmod-20261202/` 或后续同规则任务目录；执行 cargo/测试先创建子目录并设置 TMP/TEMP。产品运行时的受管暂存路径由宿主指定，不使用 SDK 隐藏的 temp_dir()。

## 13. 实施阶段与验收矩阵

| 阶段 | 工作与验收 |
|---|---|
| A：codec | 新增 scmod crate、正式 JSON Schema、合成 fixture；读写、内容哈希命名、多包/空 payload 拒绝、元数据文件、嵌入依赖、ZIP64、大文件流式和预算 |
| B：统一发布 | 四类构建适配器、裸目录与容器分支；现有名称工程仍可读；逐字节证明封装前后 package 相同，缓存开关/元数据改变正确失效 |
| C：设置与 Actions | 全局/项目/旧配置/非法值/入队快照、zh-CN/en-US 与 Switch；Actions 成功/封装失败/取消、日志持久化、下载目标与 runtime capture 分离 |
| D：检查与库存 | 版本范围/环/同版本异字节、游戏构建 unknown、DLC、共享面板只一份、扫描裸包与手动修改、真实 TGI 索引及未覆盖状态 |
| E：受控安装 | 现有归档台账等价接管、安装别名与加载排序、资产旧版替换、存档族策略、计划后漂移、锁、文件占用、磁盘不足、崩溃恢复 |
| F：SDK 交付 | 独立消费者脱离源码树和 Tauri；x64 与 i686、依赖树、两宿主同 fixture 诊断一致；选择并验证 dev/native-sdk 集成基线 |

大改动落地前，针对最终 diff 重审回归范围并执行现有相关 suites，包括建筑缓存/写盘回读、道路构建、地图 Actions、地图资源存档导出、项目设置与 Actions UI。负例覆盖 JSON 重复键、未知格式/feature、坏摘要、路径逃逸、Windows 碰撞、链接、超限、嵌套超深、未声明文件和来源在校验后变化。

渲染与运行期验收单列：模型/纹理/材质/Graphics payload 和生命周期字段无回归；共享面板唯一实例；命名引起的真实加载优先级；用户冷启动主菜单后，再按受影响资产验证日夜、假内景与统计柱。只由用户启动游戏，按存档包集合隔离规则部署。codec 或静态回读通过不能代替这些验收。

本次文档核对范围：构建出口与清单代码、SDK 分支存在性、旧规划和官方参考；未运行构建/回归/游戏，也未实现开关或重命名。实施阶段的验收仍未开始。

### 2026-12-02 Rust 基础库实现进度

后续开发新增独立 [scmod crate](../crates/scmod/README.md)，已实现强类型清单、SHA-256 命名、版本范围、受限 ZIP/ZIP64 读写、完整回读、路径与条目安全检查、进度/取消及稳定错误码。OpenSCP 应用侧尚未接入。当前 write 接口要求 Read + Write + Seek，以完成写后校验与最终容器哈希。

目前实施的是容器 codec 基础，不是整个 A–F 阶段完成：嵌入依赖暂返回 unsupported_feature；正式 JSON Schema、资源索引语义扫描、依赖求解、游戏环境检测、安装库存/事务、SDK umbrella feature 与 i686 验证仍待后续阶段。存档仅验证文件族声明和封装完整性，不保证城市可运行。

### 2026-12-03 OpenSCP 项目安装入口

根据后续用户要求，新增应用适配器 `src-tauri/src/distribution`：在队列原生包成功后生成 `.scmod`，保留原生 path/sha256，Actions 另记录 distribution 与封装阶段；存档目录继续保留原有导出，不交给 package 安装器。当前应用发布适配器收集现有 M1 单个主包；容器库和安装器可表达/处理多文件，尚未泛化所有构建器的附属产物收集。

开发工作台构建旁新增“安装”，仅在项目开启封装且存在对应 `.scmod` 产物时可用。项目 Settings 增加共享 Switch 与部署目录；目录留空跟随现有全局游戏目录，配置存在工程 package.json，不修改 SQLite 启动边界。全局封装偏好 UI 尚未接入；当前旧项目缺字段默认开启。

发布时不回写工程 package.json，避免使仍打开的地图编辑器 revision 失效。显式 distribution.id 优先；旧工程首次发布的稳定身份保存在工程 `.openscp/distribution.json`，随工程迁移，不放在可清理的构建缓存中。

安装先校验整个容器与摘要，再逐文件校验解压结果，复用面板/ControlNet/聚变预检。调用嵌入的 `archive_test_package.py install-scmod` 处理受控暂存、资产旧包归档、MANIFEST、安装库存、互斥与进程内失败回滚；运行环境需要 `python` 命令。异常退出遗留 pending 事务/锁会阻止继续安装并保留证据，尚无自动崩溃恢复 UI。无法确定归属的旧包资源重叠会阻断；不会静默与新版并存。

当前安装器支持工程产物与手动导入的 SCMOD v1 原生 package，保留现有面板 ABI 预检，不安装存档或任意依赖。它尚不具备完整的第三方依赖求解和游戏版本兼容性判定；清单 local-development 标记不构成游戏构建兼容性检测结果。未替换共享面板运行库，不启动游戏，不创建存档备份；真实游戏运行验收由用户执行。

本轮验证：前端 17 项、Rust 发布/安装 3 项、队列回归 3 项、共享面板预检 1 项、归档脚本 4 项均通过；cargo check、vue-tsc、ESLint 与 diff 检查通过。浏览器使用独立组件页面和模拟状态核对可用/置灰与语言切换；后端使用项目 tmp 下的真实文件与归档脚本验证提取、替换、冲突和回滚，不等同于完整桌面应用端到端或游戏运行验收。

### 2026-12-03 原生 SCMOD 管理卡片与 Releases

项目管理页新增与 Actions 同风格的 SCMOD 卡片，支持原生文件拖拽、选择文件及有预算限制的文件夹扫描。归档先完整校验，再展示名称、版本和 ID；安装请求绑定已审阅的容器哈希和默认部署目录，目录改变则停止。外部归档与工程产物共用原生预检、归档台账、库存和回滚流程。

安装库存增加完整发布清单、来源文件和安装时间，兼容旧记录。卡片汇总全局游戏目录及项目已配置部署目录中的已登记安装；缺少旧元数据时明确显示未知。文件“存在”只表示目录项存在，安装时 SHA-256 与运行期验收不混称。未登记的裸 package 不伪装成 SCMOD 安装记录。

Releases 新增 `.build/releases/*.scmod` 扫描和格式标签，保留原生 package 与独立面板记录，并沿用真实产物路径的文件管理器定位。列表只读取有边界的容器元数据，完整内容校验在导入/安装时执行。前端、Rust、归档脚本及浏览器示例数据检查分别记录；本轮不改动真实游戏目录。

## 14. 外部体系借鉴

[Fabric 官方清单说明](https://docs.fabricmc.net/develop/loader/fabric-mod-json)提供 ID、版本、运行依赖和嵌套 JAR 的声明模式。本设计借鉴声明与独立依赖身份，不移植 Java entrypoint 或假设 SimCity 支持类似加载器。

[Forge 官方 Mod Files 文档](https://docs.minecraftforge.net/en/latest/gettingstarted/modfiles/)将模组属性、依赖及版本范围明确建模。本设计借鉴其明确依赖合同；版本表达采用上文统一语法，不混入 Maven 范围。两者的加载排序机制都不构成 SimCity 包优先级的证据。

上述为设计选择与参考的映射，不是 `.scmod` 已有实现或兼容 Minecraft 的声明。
