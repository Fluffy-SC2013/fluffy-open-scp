# 地图编辑器：保存即提交地形（笔迹烘焙）与笔刷上限

## 问题

编辑器的地形由 `generation`（灰度图/噪声/海岸）+ `strokes`（笔刷笔迹）派生，画布上的每次落笔都会往文档里追加一条 stroke，撤销就是弹出最后一条。旧实现把这个列表硬编码限制为 256 条（前后端各一处），而这个数字只是早期手工编辑的假设：生成阶段本身就会写入大量 `level`/`wind` 笔迹（现有项目一次生成就有 180 条以上），所以用户很快被卡死；保存并不会提交笔迹，因此上限也不会释放。提示还只显示在画布底部的一行小字里，几乎看不到。

## 修改

1. **上限 256 → 16384**（`src-tauri/src/mod_flow_map_editor.rs` 的 `MAX_STROKES`；`MapProjectWorkbench.vue` 与 `MapPreviewPane.vue` 的 `STROKE_LIMIT`）。真正的尺寸边界仍是保存时的 4 MiB 文档限制。
2. **保存即烘焙**（`mod_flow_map_editor_terrain::bake_height_strokes`）：
   - 保存时用与预览一致的高度场（`height_field`，不含构建期才加的 coastal freeboard）生成 16 位 PNG，写入 `assets/maps/heightmaps/baked-<hash>.png`；行序按 `native_height::import` 的南向约定翻转，16 位样本逐值无损。
   - 文档切换为新的 `generation.mode = "baked"`：读取该 PNG 时**不再重采样平滑、不再按 maxElevation 二次缩放、不再加构建期 freeboard**，因此保存后的地形与保存前所见逐样本一致。
   - 清空高度类笔迹（`raise/lower/level`），保留资源类笔迹（`wind/coal/ore/oil/soil/waterTable` 等，它们不参与高度）。
   - 每次保存都重新开始笔迹预算，满足「保存即重置次数」。
3. **提示改为右下角 toast**：达到上限时由 `useToast().warning` 弹出「已达到笔刷次数上限，请保存以重置笔刷次数」，保存成功后自动复位；画布底部那行小字已移除。

## 验证

- `cargo check` 通过；新增单元测试 `saving_bakes_height_strokes_and_empties_the_budget`（烘焙后 `mode=baked`、高度笔迹清空、重新读取的高度场与保存前逐值相等）。
- `npx vue-tsc --noEmit -p tsconfig.app.json` 通过；`eslint` 通过；`MapProjectWorkbench.test.ts` 10/10、`MapTerrainBrush.test.ts` 1/1 通过。
- 未运行游戏；桌面开发版需重启后端才能加载新命令路径。

## 影响范围

- 旧文档（`grayscale`/`noise`/`coastal`）不受影响，只在**下一次保存**时被烘焙为 `baked`。原灰度图文件保留，可随时重新导入覆盖。
- 烘焙后 `maxElevation` 置空（峰值已在样本里），地形笔刷仍受同一上限约束（`clamp_maximum` 只在存在上限时生效）。
- 构建门 `mapEditor.highwayRequired` 不变：没有高速时仍拒绝构建。
