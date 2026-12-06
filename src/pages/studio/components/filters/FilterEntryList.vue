<script setup lang="ts">
import { useI18n } from "vue-i18n";
import type { FilterDocument } from "./filterColor";
defineProps<{ document: FilterDocument; busy: boolean }>();
const selected = defineModel<string>({ required: true });
defineEmits<{ add: []; remove: [id: string] }>();
const { t, locale } = useI18n();
</script>
<template>
  <nav class="filter-list" :aria-label="t('filterStudio.collection')">
    <header>
      <h2>{{ t("filterStudio.custom") }}</h2>
      <button
        class="ui-btn"
        :disabled="busy || document.entries.length >= 64"
        @click="$emit('add')"
      >
        {{ t("filterStudio.add") }}
      </button>
    </header>
    <p v-if="!document.entries.length" class="ui-hint">
      {{ t("filterStudio.noEntries") }}
    </p>
    <div
      v-for="(entry, i) in document.entries"
      :key="entry.id"
      class="entry-row"
      :class="{ active: selected === `custom:${entry.id}` }"
    >
      <button
        :disabled="busy"
        :aria-current="selected === `custom:${entry.id}` ? 'true' : undefined"
        @click="selected = `custom:${entry.id}`"
      >
        <code>{{ 21 + i }}</code
        ><span>{{
          locale.startsWith("zh") ? entry.names.zh : entry.names.en
        }}</span>
      </button>
      <button
        class="remove"
        :disabled="busy"
        :aria-label="
          t('filterStudio.removeEntry', {
            name: locale.startsWith('zh') ? entry.names.zh : entry.names.en,
          })
        "
        @click="$emit('remove', entry.id)"
      >
        ×
      </button>
    </div>
    <header>
      <h2>{{ t("filterStudio.original") }}</h2>
    </header>
    <button
      v-for="(name, slot) in document.originalNames"
      :key="slot"
      class="original-row"
      :class="{ active: selected === `original:${slot}` }"
      :disabled="busy"
      :aria-current="selected === `original:${slot}` ? 'true' : undefined"
      @click="selected = `original:${slot}`"
    >
      <code>{{ slot }}</code
      ><span>{{ locale.startsWith("zh") ? name.zh : name.en }}</span>
    </button>
  </nav>
</template>
<style scoped>
/* Hallmark · Workbench · design.md */
.filter-list {
  min-width: 0;
  min-height: 0;
  overflow: auto;
  border-inline-end: 1px solid var(--border);
  padding: 8px;
}
header {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 8px;
  min-height: 32px;
  margin-block: 0 8px;
}
header:not(:first-child) {
  margin-block-start: 16px;
}
h2 {
  font-size: var(--text-caption, 12px);
  color: var(--muted-foreground);
  margin: 0;
  font-weight: 600;
}
.entry-row {
  display: flex;
  min-width: 0;
}
.entry-row > button:first-child {
  flex: 1;
  min-width: 0;
}
.entry-row > button,
.original-row {
  display: flex;
  align-items: center;
  gap: 8px;
  min-height: 28px;
  padding: 4px 6px;
  text-align: start;
  font-size: var(--text-body, 13px);
}
.original-row {
  width: 100%;
}
button span {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
code {
  color: var(--muted-foreground);
  font: var(--text-caption, 12px) var(--font-mono);
  min-width: 20px;
}
.original-row,
.entry-row > button {
  background: transparent;
  border: 0;
  border-radius: var(--radius-sm);
  color: var(--foreground);
  cursor: pointer;
}
.original-row:hover:not(:disabled),
.entry-row > button:hover:not(:disabled) {
  background: var(--surface-hover);
}
.original-row:active:not(:disabled),
.entry-row > button:active:not(:disabled) {
  background: color-mix(in srgb, var(--primary) 10%, var(--surface-hover));
}
.original-row[aria-current="true"],
.entry-row.active > button:first-child {
  background: color-mix(in srgb, var(--primary) 14%, transparent);
  color: var(--primary);
}
.original-row[aria-current="true"]:hover:not(:disabled),
.entry-row.active > button:first-child:hover:not(:disabled) {
  background: color-mix(in srgb, var(--primary) 20%, transparent);
}
.original-row[aria-current="true"]:active:not(:disabled),
.entry-row.active > button:first-child:active:not(:disabled) {
  background: color-mix(in srgb, var(--primary) 28%, transparent);
}
.original-row:focus-visible,
.entry-row > button:focus-visible {
  outline: 2px solid var(--ring);
  outline-offset: -2px;
}
.original-row:disabled,
.entry-row > button:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}
.original-row code,
.entry-row code {
  color: inherit;
  opacity: 0.7;
}
.remove {
  color: var(--muted-foreground);
}
</style>
