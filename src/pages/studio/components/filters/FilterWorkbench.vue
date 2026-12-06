<script setup lang="ts">
import { computed, shallowRef, toRef, watch } from "vue";
import { useI18n } from "vue-i18n";
import { open } from "@tauri-apps/plugin-dialog";
import FButton from "@/components/ui/FButton.vue";
import FilterSourceConfiguration from "./FilterSourceConfiguration.vue";
import { useFilterProject } from "./useFilterProject";
import type { FilterEntry, FilterNames, FilterView } from "./filterColor";
import FilterEntryList from "./FilterEntryList.vue";
import FilterControls from "./FilterControls.vue";
import FilterPreview from "./FilterPreview.vue";
const props = defineProps<{ project: string }>();
const emit = defineEmits<{ settings: []; ready: [ready: boolean] }>();
const { t, te } = useI18n();
const editor = useFilterProject(toRef(props, "project")),
  selected = shallowRef("original:1");
watch(editor.document, (document, previous) => {
  if (!document) return;
  const valid = selected.value.startsWith("custom:")
    ? document.entries.some((entry) => `custom:${entry.id}` === selected.value)
    : /^original:(?:[0-9]|1[0-9]|20)$/.test(selected.value);
  if (!previous || previous.id !== document.id || !valid) {
    selected.value = document.entries[0]
      ? `custom:${document.entries[0].id}`
      : "original:1";
  }
});
watch(
  () => Boolean(editor.document.value),
  (value) => emit("ready", value),
  { immediate: true },
);
function configured(view: FilterView) {
  editor.apply(view, true);
}
async function openSettings() {
  if (editor.dirty.value && !(await editor.save())) return;
  emit("settings");
}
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
  if (selected.value === `custom:${id}`) {
    const remaining = editor.document.value?.entries[0];
    selected.value = remaining ? `custom:${remaining.id}` : "original:1";
  }
}
defineExpose({ save: editor.save });
</script>
<template>
  <section class="filter-workbench">
    <div v-if="!editor.document.value" class="filter-setup">
      <p v-if="editor.busy.value" class="ui-hint" role="status">
        {{ t("common.loading") }}
      </p>
      <template v-else
        ><FilterSourceConfiguration
          :project="project"
          initial
          @configured="configured"
        />
        <p v-if="error" class="ui-error" role="alert">
          {{ error }}
          <FButton variant="ghost" @click="editor.load">{{
            t("common.retry")
          }}</FButton>
        </p></template
      >
    </div>
    <template v-else>
      <header class="filter-toolbar">
        <strong>{{ t("filterStudio.title") }}</strong
        ><span class="ui-hint">{{
          t(editor.dirty.value ? "filterStudio.unsaved" : "filterStudio.saved")
        }}</span
        ><FButton
          variant="secondary"
          :disabled="editor.busy.value"
          @click="openSettings"
          >{{ t("filterStudio.setup.settings") }}</FButton
        ><FButton
          variant="secondary"
          :disabled="editor.busy.value"
          @click="choosePreview"
          >{{ t("filterStudio.loadImage") }}</FButton
        ><FButton
          :disabled="editor.busy.value || !editor.dirty.value"
          @click="editor.save"
          >{{ t("common.save") }}</FButton
        >
      </header>
      <p v-if="error" class="error" role="alert">{{ error }}</p>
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
/* Hallmark · Workbench · design.md */
.filter-workbench {
  min-width: 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}
.filter-setup {
  display: flex;
  flex: 1;
  min-height: 0;
  flex-direction: column;
  align-items: center;
  justify-content: safe center;
  gap: 12px;
  padding: 24px;
  overflow: auto;
}
.filter-toolbar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  flex: none;
  gap: 8px;
  padding: 8px 12px;
  border-block-end: 1px solid var(--border);
}
.filter-toolbar strong {
  font-size: var(--text-section, 14px);
}
.filter-toolbar > span {
  flex: 1;
}
.filter-layout {
  display: grid;
  grid-template-columns: 180px minmax(0, 1fr) 300px;
  flex: 1;
  min-height: 0;
  overflow: hidden;
}
.source-status {
  flex: none;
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
  font-size: var(--text-body, 13px);
  flex: none;
  margin: 0;
}
@media (max-width: 1000px) {
  .filter-layout {
    grid-template-columns: 150px minmax(0, 1fr);
    grid-template-rows: minmax(160px, 1fr) minmax(0, 1fr);
  }
  .filter-layout :deep(.filter-controls) {
    grid-column: 2;
    border-block-start: 1px solid var(--border);
  }
  .filter-layout :deep(.filter-list) {
    grid-row: span 2;
  }
}
@media (max-width: 600px) {
  .filter-setup {
    padding: 8px;
  }
  .filter-layout {
    display: flex;
    flex-direction: column;
    overflow: auto;
  }
  .filter-layout :deep(.filter-list) {
    flex: none;
    max-height: 180px;
    border-block-end: 1px solid var(--border);
  }
  .filter-layout :deep(.filter-preview) {
    min-height: 260px;
    flex: none;
  }
  .filter-layout :deep(.filter-controls) {
    flex: none;
    overflow: visible;
  }
}
</style>
