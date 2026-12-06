<script setup lang="ts">
/**
 * 菜单编辑面板：显示当前选中菜单级的条目预览（图标 + 名称 + 排序）。
 * 点击条目 → 打开单条编辑 Sheet（由宿主页控制）；
 * 末位虚线加号块 → 追加新条目。底部为落库/还原动作。
 *
 * 条目缩略图优先用真实槽位图（kPropToolIconKey 提取物，toolPreview），
 * 无图时回退 FIcon 占位。游戏式 hover 提示框只属于左侧的游戏 UI 重建
 * （shadow DOM 舞台），这里是应用面板，不做游戏弹窗。
 */
import { computed, ref } from "vue";
import { storeToRefs } from "pinia";
import FIcon from "@/components/extensions/FIcon.vue";
import FEmpty from "@/components/extensions/FEmpty.vue";
import { toolIconName, toolPreview } from "@/lib/game-ui/workbench";
import { downloadBytes } from "@/lib/game-ui/menu-export";
import { tauriApi } from "@/api";
import { command } from "@/api/tauri";
import { useUiWorkbenchStore } from "@/stores/uiWorkbench";
import { useI18n } from "vue-i18n";
import { useToast } from "@/composables/useToast";
import MenuGroupingPanel from "./menu-form/MenuGroupingPanel.vue";

const { t } = useI18n();
const store = useUiWorkbenchStore();
const { activeMenu, edits, added, customCategories } = storeToRefs(store);

const editedCount = computed(() => Object.keys(edits.value).length +
  Object.values(added.value).reduce((count, entries) => count + entries.length, 0) + customCategories.value.length + store.countLimits.editCount + store.menuGroups.length + Object.keys(store.moves).length);

/** 加载失败的槽位图（如运行时资产落后于数据）→ 回退 FIcon 占位。 */
const brokenThumbs = ref<Record<string, boolean>>({});
/** 最近一次编译的覆盖警告（toast 之外常驻显示）。 */
const buildWarnings = ref<string[]>([]);

function emitEdit(id: string): void {
  const entry = activeMenu.value?.entries.find((candidate) => candidate.tool.id === id);
  if (entry) store.editingEntry = entry;
}

/** 导出 schema JSON（菜单配置过长，写文件而非剪贴板）。
 * Tauri 走保存对话框；浏览器回退为下载。 */
async function onExport(): Promise<void> {
  const json = store.exportSchema();
  try {
    const path = await tauriApi.packages.saveFile("openscp-ui-workbench.schema.json", "json");
    if (path) {
      let base64 = "";
      for (const byte of new TextEncoder().encode(json)) base64 += String.fromCharCode(byte);
      await command("write_export_file", {
        request: { path, dataBase64: btoa(base64) },
      });
      return;
    }
  } catch {
    // 非 Tauri 环境 → 下载回退
  }
  downloadBytes(
    new TextEncoder().encode(json),
    "openscp-ui-workbench.schema.json",
    "application/json",
  );
}

/** 编译 .package 并让用户选择保存位置（与导出 JSON 同一套交互）。
 * 非 Tauri 环境回退为下载。结果用 toast 通知（不用系统弹窗）。 */
const toast = useToast();

async function onBuild(): Promise<void> {
  let result: Awaited<ReturnType<typeof store.buildGameExport>>;
  try { result = await store.buildGameExport(); }
  catch (error) {
    toast.error(error instanceof Error ? error.message : t(store.menuGroups.length || Object.keys(store.moves).length ? "studio.workbench.organizationWriteFailed" : "studio.workbench.countLimitsWriteFailed"));
    return;
  }
  if (result.entryCount === 0) {
    toast.warning(t("studio.workbench.buildEmpty"));
    return;
  }
  buildWarnings.value = result.warnings;
  const summary = t("studio.workbench.buildComplete", {
    entries: result.entryCount,
    locales: result.localeCount,
  });
  try {
    const path = await tauriApi.packages.saveFile("OpenSCP-ui-overlay.package", "package");
    if (path) {
      let base64 = "";
      for (const byte of result.bytes) base64 += String.fromCharCode(byte);
      await command("write_export_file", {
        request: { path, dataBase64: btoa(base64) },
      });
      toast.success(summary, { title: path });
      return;
    }
  } catch {
    // 非 Tauri 环境 → 下载回退
  }
  downloadBytes(result.bytes, "OpenSCP-ui-overlay.package", "application/octet-stream");
  toast.success(summary);
}

function onAdd(): void {
  if (!activeMenu.value) return;
  store.addItem(activeMenu.value.id, t("studio.workbench.newItem"), null);
  const additions = store.added[activeMenu.value.id] ?? [];
  const created = additions.at(-1);
  if (created && activeMenu.value) {
    store.editingEntry = { menuId: activeMenu.value.id, tool: created, isNew: true };
  }
}
</script>

<template>
  <aside class="menu-panel">
    <header class="panel-head">
      <div>
        <p class="panel-eyebrow">{{ t("studio.workbench.panelTitle") }}</p>
        <h2 class="panel-title">
          {{ activeMenu?.label ?? "—" }}
          <span v-if="activeMenu" class="panel-count">{{ activeMenu.entries.length }}</span>
        </h2>
      </div>
      <span v-if="editedCount" class="edit-badge">{{ editedCount }} Δ</span>
    </header>

    <MenuGroupingPanel v-if="activeMenu" :menu-id="activeMenu.id" />
    <FEmpty
      v-if="!activeMenu"
      class="empty-body"
      variant="compact"
      icon-name="MousePointerClick"
      :title="t('studio.workbench.panelHint')"
    />

    <div v-else class="item-list">
      <p v-if="activeMenu.entries.length === 0" class="empty-menu">
        {{ t('studio.workbench.emptyMenu') }}
      </p>
      <button
        v-for="entry in activeMenu.entries"
        :key="entry.tool.id"
        type="button"
        class="item-card"
        @click="emitEdit(entry.tool.id)"
      >
        <span class="item-thumb">
          <img
            v-if="toolPreview(entry.tool) && !brokenThumbs[entry.tool.id]"
            class="item-img"
            :class="{ locked: entry.tool.locked }"
            :src="toolPreview(entry.tool) ?? undefined"
            alt=""
            @error="brokenThumbs[entry.tool.id] = true"
          />
          <FIcon v-else :name="toolIconName(entry.tool)" :size="22" aria-label="" />
        </span>
        <span class="item-body">
          <span class="item-label">
            {{ entry.tool.label }}
            <span v-if="entry.isNew" class="tag-new">{{ t("studio.workbench.newTag") }}</span>
            <span v-else-if="edits[entry.tool.id]" class="tag-edit">Δ</span>
          </span>
          <span class="item-meta">
            <span class="tabnum">pos {{ entry.tool.pos }}</span>
            <span class="dot">·</span>
            <span>{{
              entry.tool.source === "locale"
                ? t("studio.workbench.srcLocale")
                : entry.tool.source === "preset"
                  ? t("studio.workbench.srcPreset")
                  : t("studio.workbench.srcUnresolved")
            }}</span>
          </span>
          <span v-if="entry.tool.cost !== null && entry.tool.cost !== undefined || entry.tool.upkeep !== null && entry.tool.upkeep !== undefined" class="item-meta item-finance">
            <span>{{ t("studio.workbench.costShort") }} {{ entry.tool.cost ?? "—" }}</span>
            <span class="dot">·</span>
            <span>{{ t("studio.workbench.upkeepShort") }} {{ entry.tool.upkeep ?? "—" }}</span>
          </span>
        </span>
        <FIcon class="item-chev" name="ChevronRight" :size="14" aria-label="" />
      </button>

      <!-- 菜单末位：新增 -->
      <button type="button" class="add-tile" @click="onAdd">
        <span class="add-plus" aria-hidden="true">＋</span>
        <span>{{ t("studio.workbench.addItem") }}</span>
      </button>
    </div>


    <ul v-if="buildWarnings.length > 0" class="build-warnings">
      <li v-for="(warning, index) in buildWarnings" :key="index">{{ warning }}</li>
    </ul>

    <footer class="panel-foot">
      <button type="button" class="foot-btn primary" :disabled="!editedCount" @click="onBuild">
        {{ t("studio.workbench.buildPackage") }}
      </button>
      <button type="button" class="foot-btn primary" @click="onExport">
        {{ t("studio.workbench.export") }}
      </button>
      <button type="button" class="foot-btn danger" :disabled="!editedCount" @click="store.resetAll()">
        {{ t("studio.workbench.reset") }}
      </button>
    </footer>
  </aside>
</template>

<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.menu-panel {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-lg);
  display: flex;
  flex-direction: column;
  min-height: 0;
  width: 320px;
}
.panel-head {
  align-items: center;
  border-bottom: 1px solid var(--border);
  display: flex;
  justify-content: space-between;
  padding: var(--space-lg) var(--space-lg) var(--space-md);
}
.panel-eyebrow {
  color: var(--muted-foreground);
  font-size: var(--text-micro);
  font-weight: 600;
  letter-spacing: 0.08em;
  margin: 0;
  text-transform: uppercase;
}
.panel-title {
  font-size: var(--text-section);
  margin: 2px 0 0;
}
.panel-count {
  background: var(--surface-hover);
  border-radius: 999px;
  color: var(--muted-foreground);
  font-size: var(--text-caption);
  padding: 1px var(--space-md);
  vertical-align: 2px;
}
.edit-badge {
  background: color-mix(in srgb, var(--primary) 14%, transparent);
  border-radius: 999px;
  color: var(--primary);
  font-size: var(--text-caption);
  font-weight: 600;
  padding: var(--space-2xs) var(--space-md);
}
.item-list {
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: var(--space-sm);
  list-style: none;
  margin: 0;
  min-height: 0;
  overflow: auto;
  padding: var(--space-md);
}
.empty-menu {
  color: var(--muted-foreground);
  font-size: var(--text-caption);
  line-height: 1.5;
  margin: 8px 2px;
}
.empty-body {
  flex: 1;
  min-height: 0;
  overflow: auto;
  /* 撑高后 grid 行不再 stretch：图标+文字整组垂直居中，行距统一 1rem */
  align-content: center;
  gap: 1rem;
  padding: var(--space-2xl) var(--space-xl);
}
.empty-body :deep(.f-empty-title) {
  margin-top: 0;
}
.item-card {
  align-items: center;
  background: transparent;
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  cursor: pointer;
  display: flex;
  gap: var(--space-md);
  padding: var(--space-md) var(--space-md);
  text-align: start;
  transition: background-color 120ms ease, border-color 120ms ease;
  width: 100%;
}
.item-card:hover {
  background: var(--surface-hover);
  border-color: var(--border-strong);
}
.item-thumb {
  align-items: center;
  background: var(--surface-hover);
  border-radius: var(--radius-sm);
  color: var(--muted-foreground);
  display: inline-flex;
  flex: none;
  height: 44px;
  justify-content: center;
  overflow: hidden;
  width: 44px;
}
.item-img {
  height: 100%;
  object-fit: contain;
  width: 100%;
}
.item-img.locked {
  filter: grayscale(0.4) brightness(0.95);
}


.item-body {
  display: flex;
  flex-direction: column;
  gap: var(--space-2xs);
  min-width: 0;
}
.item-label {
  color: var(--foreground);
  font-size: var(--text-caption);
  font-weight: 600;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.tag-new {
  background: color-mix(in srgb, var(--success) 16%, transparent);
  border-radius: 999px;
  color: var(--success);
  font-size: var(--text-micro);
  margin-inline-start: 4px;
  padding: 0 var(--space-sm);
  vertical-align: 1px;
}
.tag-edit {
  color: var(--primary);
  font-size: var(--text-micro);
  margin-inline-start: 4px;
}
.item-meta {
  color: var(--muted-foreground);
  display: flex;
  font-size: var(--text-micro);
  gap: 5px;
}
.dot {
  opacity: 0.5;
}
.item-chev {
  color: var(--muted-foreground);
  flex: none;
  margin-inline-start: auto;
}
.add-tile {
  align-items: center;
  background: transparent;
  border: 1.5px dashed var(--border-strong);
  border-radius: var(--radius-md);
  color: var(--muted-foreground);
  cursor: pointer;
  display: flex;
  font-size: var(--text-caption);
  gap: var(--space-md);
  justify-content: center;
  padding: var(--space-lg);
  transition: border-color 120ms ease, color 120ms ease;
}
.add-tile:hover {
  border-color: var(--primary);
  color: var(--primary);
}
.add-plus {
  font-size: var(--text-section);
}
.build-warnings {
  color: var(--warning, #d9a03f);
  font-size: var(--text-caption);
  line-height: 1.5;
  list-style: none;
  margin: 0;
  padding: 0 var(--space-lg);
}
.build-warnings li::before {
  content: "⚠ ";
}
.panel-foot {
  border-top: 1px solid var(--border);
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-md);
  padding: var(--space-md) var(--space-lg);
}
.foot-btn {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  color: var(--foreground);
  cursor: pointer;
  flex: 1;
  font-size: var(--text-caption);
  height: 32px;
  padding: 0 var(--space-sm);
  transition: border-color 120ms ease, color 120ms ease;
  white-space: nowrap;
}
.panel-foot .foot-btn:first-child {
  flex-basis: 100%;
}
.foot-btn:hover:not(:disabled) {
  border-color: var(--primary);
  color: var(--primary);
}
/* primary 实底按钮 hover 只提亮，不能把文字染成同底色（否则字消失） */
.foot-btn.primary:hover:not(:disabled) {
  border-color: var(--primary);
  color: var(--primary-foreground, #fff);
  filter: brightness(1.1);
}
.foot-btn.primary {
  background: var(--primary, #0b78fe);
  border-color: var(--primary, #0b78fe);
  color: var(--primary-foreground, #fff);
  font-weight: 600;
}
.foot-btn.primary:hover:not(:disabled) {
  filter: brightness(1.08);
}
.foot-btn.danger:hover:not(:disabled) {
  border-color: var(--danger);
  color: var(--danger);
}
.foot-btn:disabled {
  cursor: default;
  opacity: 0.45;
}
.tabnum {
  font-variant-numeric: tabular-nums;
}
</style>
