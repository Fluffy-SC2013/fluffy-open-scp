# 地图编辑器 package.json / schema 构建契约（2026-11-29）

地图继续使用 `openscp.mod` v2、`mod_type: "map"`、现有 `nodes` / `internal_dependencies` / `schemas/map/*.json`，不建立第二套生产构建系统。`sc-map` 的独立离线 CLI 仍只是编辑器数据工具；生产构建沿用 `mod_flow` 的已存 schema → IM → DBPF → 回读。

## package.json 登记

初始化、`save-node` 和 `map-project-save` 都在写入新 schema revision 后，以原子写入 package.json 作为提交点，维护以下字段：

```json
{
  "mod_type": "map",
  "map": {
    "version": 1,
    "generation": [{"node": "noise-height-2", "config": {
      "input_mode": "noise", "seed": 523, "algorithm": "fbm-v1"
    }}],
    "entries": [{"node": "map-metadata-6", "config": {
      "region_name_zh_cn": "半水湾", "region_name_en_us": "Half Coast",
      "region_description_zh_cn": "地图说明", "region_description_en_us": "Map description",
      "selection_image": "assets/maps/images/selection.png"
    }}],
    "assets": [{"node": "static-resource-8", "path": "assets/maps/images/selection.png", "tgi": "2F7D0004:00000000:12345678"}]
  },
  "dependencies": [{"node": "noise-height-2", "kind": "grayscale", "path": "assets/maps/heightmaps/source.png"}]
}
```

上例是字段结构片段，实际 generation config 保存完整原有参数（octaves、lacunarity、persistence、base_meters 等），不只是 seed。noise 模式不登记 grayscale 依赖；切换 grayscale 模式时登记当前 `grayscale_asset`，不保留上一种输入模式的过期依赖。`dependencies` 是地图输入描述数组，不是 npm 软件依赖；与 `internal_dependencies` 的图连线和 `outer_dependencies` 的游戏资源来源分开。

`map.entries[*].config` 保留词条 schema 的全部字段，包括两种语言、图片和将来的扩展字段。图片支持 selection_image / loading_image / thumbnail_image 登记；写入 DBPF 的静态图片继续使用 static-resource 节点声明真实 TGI，避免仅登记路径就声称已完成游戏绑定。

登记数据来自已保存 schema revisions；不能单独手改 package.json 的 map/dependencies，留下与 schema 不同的另一份值。读取/构建发现不一致即停止。无 map 登记的旧工程仍能打开、按旧契约构建，下一次保存自动登记。

## 后端调用

现有 mod-flow dispatch 增加：

- `map-project-read`：读取 package.json、已存 schemas、diagnostics 和 IM。
- `map-project-save`：payload `{ revision, schemas }`；提交完整现有节点 schema 集合，保留节点身份、图结构和 schema_version=1。一次保存高度来源、seed、词条及静态资源配置。旧 revision 拒绝，schema 文件按内容哈希命名，package.json 原子切换所有指针。
- 普通 `save-node` 仍可用，同时更新地图登记。

灰度图、图片、静态资源和生态 brush 统一检查项目相对路径，拒绝越界、符号链接、缺失文件，并计算 SHA-256 纳入 IM。来源游戏包继续沿用现有外部 package/group 检查。现有生产 grayscale 分支要求 4096²，沿用既有采样方向；不要把 sc-map 局部高度场的分辨率/北南翻转约定直接套入该旧分支。

## Actions

`enqueue_project` 识别启用现有工作流的 map 项目，读取保存版本生成内部 ticket（revision + 输入指纹），不接受用户粘贴地图 schema 作为替代。队列执行再次读取工程并校验 ticket，随后调用原有 mod_flow::build。资源改变、配置改变、校验失败都停止构建，阶段 `map::saved_project` 保留原始错误。图片等依赖还在最终写包前重新校验；未入 IM 的旧文件不能被静默复用。产物仍执行现有 DBPF 资源数量及逐资源 payload 回读检查。

## 森林、沙漠与验收边界

森林继续使用 `region_authoring/forest.rs` 已由用户验证的城市密度 + ED mip 链；本次不更改或用另一个算法替换它。沙漠暂缓。

登记与调度完成，不代表原来被闸门拒绝的 city-slots/resources/roads/map-metadata configure 分支已获游戏验收；这些写入仍保持原有硬闸门，不能靠设置 preserve 绕过实际编辑。半水湾生成器的已验证森林能力也不等于任意旧地图的森林 EcoMap 独立更新已验证。

静态检查记录：新增登记/保存/依赖/Actions 测试，运行现有 mod_flow 和 build_queue 回归，以及 sc-map / sc-properties 地图库回归。游戏启动、3D UI 实测和部署不在本轮执行。

## 本轮验证结果

- 最终应用 lib test 编译通过。Windows 原测试 EXE 的 Common Controls 缺失导致 `0xc0000139`；仅对工作区测试副本嵌入既有 v6 manifest，并将测试子进程 TEMP/TMP 指向工作区 scratch 后运行，不改变产品 EXE、系统设置或数据库。
- `mod_flow`：20 passed，4 ignored。其中原版地图用例随后单独启用并通过；其余 3 个忽略用例依赖 Blender/用户场景或社区资产，本轮未启用。
- `build_queue`：3 passed。
- 原版 Titan Gorge `retail_map_flow_builds_all_height_tiles`：显式提供安装的 RegionTerrain0，1 passed；341 张高度切片、4096² 高度样本在零偏移下保持一致。这是原版源包到新产物的静态回读，不是部署包对比或游戏运行验收。
- `sc-map`：4 passed；`sc-properties`：144 passed，1 个原有 ignored。
- `git diff --check` 通过。测试输出在 `tmp/map-schema-tests/`；编译和库回归日志在 `tmp/map-schema-*-regression.log` / `tmp/map-schema-final-compile.log`。

## 2026-11-29 完整样本复现入口

已补齐 `workflow: "half-coast"` / `map-recipe`，详见 `half-coast-reproduction-20261129.md`。该入口保持 `mod_type: map`，仍走本文件描述的保存版本及 Actions 队列流程。recipe/version、seed、各语言 labels、forest 与 artwork 合约、五份原版来源及两份有效共享 UI 来源均登记在 package.json。共享 UI sidecar 以自身内容哈希命名，避免更换运行库版本时与同一地图包哈希目录内的旧资源冲突。

完整复现输出已与最新森林样本 SHA-256 `b4006bba97f5b26e34b072e91ed68b8156670e2ff8fedf19429923cc203fccc1` 比较，完整包字节与 714 个资源一致；本配方的通过不解除其它任意地图写入分支的原有闸门。
