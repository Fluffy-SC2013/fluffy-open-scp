<script setup lang="ts">
import { computed, shallowRef, toRef } from "vue";
import { useI18n } from "vue-i18n";
import { open, confirm } from "@tauri-apps/plugin-dialog";
import { useFilterProject } from "./useFilterProject";
import type { FilterEntry, FilterNames } from "./filterColor";
import FilterEntryList from "./FilterEntryList.vue";
import FilterControls from "./FilterControls.vue";
import FilterPreview from "./FilterPreview.vue";
const props = defineProps<{ project: string }>();
const { t, te } = useI18n();
const editor = useFilterProject(toRef(props, "project")),
  selected = shallowRef("original:1");
const paths = shallowRef({ appPath: "", menuPath: "", enPath: "", zhPath: "" });
const entry = computed(() =>
  editor.document.value?.entries.find(
    (e) => `custom:${e.id}` === selected.value,
  ),
);
const slot = computed(
  () => entry.value?.base ?? Number(selected.value.split(":")[1] || 1),
);
const names = computed(
  () => entry.value?.names ?? editor.document.value?.originalNames[slot.value],
);
const error = computed(() =>
  editor.error.value
    ? t(
        te(`filterStudio.errors.${editor.error.value}`)
          ? `filterStudio.errors.${editor.error.value}`
          : "filterStudio.errors.filter_operation_failed",
      )
    : "",
);
async function choose(key: keyof typeof paths.value) {
  try {
    const path = await open({
      multiple: false,
      directory: false,
      title: t(`filterStudio.${key}`),
      filters: [{ name: "package", extensions: ["package"] }],
    });
    if (typeof path === "string") paths.value = { ...paths.value, [key]: path };
  } catch {
    editor.error.value = "filter_operation_failed";
  }
}
async function importSource() {
  if (
    editor.document.value &&
    !(await confirm(t("filterStudio.replaceSource"), {
      title: t("filterStudio.importSource"),
      kind: "warning",
    }))
  )
    return;
  if (!paths.value.appPath) await choose("appPath");
  if (paths.value.appPath) {
    await editor.importSource(paths.value);
    selected.value = "original:1";
  }
}
async function choosePreview() {
  try {
    const path = await open({
      multiple: false,
      directory: false,
      title: t("filterStudio.loadImage"),
      filters: [{ name: "Image", extensions: ["png", "jpg", "jpeg", "webp"] }],
    });
    if (typeof path === "string") await editor.importPreview(path);
  } catch {
    editor.error.value = "filter_preview_invalid";
  }
}
function changeNames(value: FilterNames) {
  const doc = editor.document.value;
  if (!doc) return;
  if (entry.value) changeEntry({ ...entry.value, names: value });
  else
    editor.document.value = {
      ...doc,
      originalNames: doc.originalNames.map((name, i) =>
        i === slot.value ? value : name,
      ),
    };
}
function changeEntry(value: FilterEntry) {
  const doc = editor.document.value;
  if (doc)
    editor.document.value = {
      ...doc,
      entries: doc.entries.map((e) => (e.id === value.id ? value : e)),
    };
}
function add() {
  const id = editor.add();
  if (id) selected.value = `custom:${id}`;
}
function remove(id: string) {
  editor.remove(id);
  if (selected.value === `custom:${id}`) selected.value = "original:1";
}
defineExpose({ save: editor.save });
</script>
<template>
  <section class="filter-workbench">
    <header class="filter-toolbar">
      <strong>{{ t("filterStudio.title") }}</strong
      ><span class="ui-hint">{{
        editor.dirty.value
          ? t("filterStudio.unsaved")
          : editor.document.value
            ? t("filterStudio.saved")
            : ""
      }}</span
      ><button
        class="ui-btn"
        :disabled="editor.busy.value"
        @click="importSource"
      >
        {{ t("filterStudio.importSource") }}</button
      ><button
        class="ui-btn"
        :disabled="editor.busy.value || !editor.document.value"
        @click="choosePreview"
      >
        {{ t("filterStudio.loadImage") }}</button
      ><button
        class="ui-btn primary"
        :disabled="editor.busy.value || !editor.document.value"
        @click="editor.save"
      >
        {{ t("common.save") }}
      </button>
    </header>
    <details class="source-options">
      <summary>{{ t("filterStudio.sourceOptions") }}</summary>
      <div class="source-fields">
        <label
          v-for="key in ['appPath', 'menuPath', 'enPath', 'zhPath'] as const"
          :key="key"
          ><span>{{ t(`filterStudio.${key}`) }}</span
          ><input
            class="ui-input"
            :value="paths[key]"
            :disabled="editor.busy.value"
            @input="
              paths = {
                ...paths,
                [key]: ($event.target as HTMLInputElement).value,
              }
            "
          /><button
            class="ui-btn"
            :disabled="editor.busy.value"
            @click="choose(key)"
          >
            {{ t("filterStudio.browse") }}
          </button></label
        >
        <p class="ui-hint">{{ t("filterStudio.sourceHint") }}</p>
      </div>
    </details>
    <p v-if="error" class="error" role="alert">
      {{ error }}
      <button
        v-if="!editor.document.value"
        class="ui-btn"
        :disabled="editor.busy.value"
        @click="editor.load"
      >
        {{ t("common.retry") }}
      </button>
    </p>
    <p v-if="!editor.document.value" class="empty ui-hint">
      {{ t(editor.busy.value ? "common.loading" : "filterStudio.empty") }}
    </p>
    <template v-else>
      <div class="source-status ui-hint">
        {{ t("filterStudio.sourceMenu") }}
        <code>{{ editor.document.value.source.menuSource }}</code
        ><span>{{
          t("filterStudio.entryCount", {
            count: editor.document.value.entries.length,
          })
        }}</span>
      </div>
      <div class="filter-layout">
        <FilterEntryList
          v-model="selected"
          :document="editor.document.value"
          :busy="editor.busy.value"
          @add="add"
          @remove="remove"
        /><FilterPreview
          :base="slot"
          :png="editor.bases.value.find((b) => b.slot === slot)?.png"
          :entry="entry"
          :image="editor.preview.value"
        /><FilterControls
          v-if="names"
          :names="names"
          :entry="entry"
          :original-names="editor.document.value.originalNames"
          :busy="editor.busy.value"
          @names="changeNames"
          @entry="changeEntry"
        />
      </div>
    </template>
  </section>
</template>
<style scoped>
/* Hallmark · pre-emit critique: P5 H5 E4 S5 R5 V4 · Workbench · design.md */
.filter-workbench {
  min-width: 0;
  display: flex;
  flex-direction: column;
  overflow: auto;
}
.filter-toolbar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  padding: 8px 12px;
  border-block-end: 1px solid var(--border);
}
.filter-toolbar strong {
  font-size: var(--text-section);
}
.filter-toolbar > span {
  flex: 1;
}
.source-options {
  padding: 8px 12px;
  border-block-end: 1px solid var(--border);
  font-size: var(--text-caption);
}
summary {
  cursor: pointer;
  color: var(--muted-foreground);
}
.source-fields {
  display: grid;
  gap: 8px;
  padding-block-start: 8px;
}
.source-fields label {
  display: grid;
  grid-template-columns: max-content minmax(0, 1fr) max-content;
  align-items: center;
  gap: 8px;
}
.source-fields span {
  white-space: nowrap;
}
.filter-layout {
  display: grid;
  grid-template-columns: 180px minmax(0, 1fr) 300px;
  flex: 1;
  min-height: 480px;
}
.source-status {
  padding: 6px 12px;
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  border-block-end: 1px solid var(--border);
}
.source-status > span {
  margin-inline-start: auto;
}
.error {
  color: var(--danger);
  padding: 8px 12px;
  font-size: var(--text-body);
}
.empty {
  padding: 24px 12px;
}
@media (max-width: 1200px) {
  .filter-layout {
    grid-template-columns: 150px minmax(0, 1fr);
  }
  .filter-layout :deep(.filter-controls) {
    grid-column: 2;
    border-block-start: 1px solid var(--border);
  }
  .filter-layout :deep(.filter-list) {
    grid-row: span 2;
  }
}
@media (min-width: 1201px) {
  .filter-layout {
    max-height: max(480px, calc(100vh - 360px));
  }
}
@media (max-width: 600px) {
  .filter-layout {
    grid-template-columns: minmax(0, 1fr);
  }
  .filter-layout :deep(.filter-controls) {
    grid-column: 1;
  }
  .filter-layout :deep(.filter-list) {
    grid-row: auto;
    max-height: 180px;
    border-block-end: 1px solid var(--border);
  }
  .source-fields label {
    grid-template-columns: max-content minmax(0, 1fr) max-content;
  }
}
</style>
