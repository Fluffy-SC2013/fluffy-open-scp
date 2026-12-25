<script setup lang="ts">
import { computed, useId } from "vue";
import { useI18n } from "vue-i18n";
import FSelect from "@/components/ui/FSelect.vue";
import {
  defaults,
  ranges,
  type FilterEntry,
  type FilterNames,
  type FilterParameters,
} from "./filterColor";
const props = defineProps<{
  names: FilterNames;
  entry?: FilterEntry;
  originalNames: FilterNames[];
  busy: boolean;
}>();
const emit = defineEmits<{
  names: [names: FilterNames];
  entry: [entry: FilterEntry];
}>();
const { t, locale } = useI18n();
const id = useId();
const bases = computed(() =>
  props.originalNames
    .slice(0, 18)
    .map((name, value) => ({
      value: String(value),
      label: locale.value.startsWith("zh") ? name.zh : name.en,
    })),
);
const controls = Object.keys(ranges) as (keyof FilterParameters)[];
function change(key: keyof FilterParameters, raw: string) {
  if (!props.entry) return;
  const value = Number(raw);
  if (!Number.isFinite(value)) return;
  emit("entry", {
    ...props.entry,
    parameters: {
      ...props.entry.parameters,
      [key]: Math.min(ranges[key][1], Math.max(ranges[key][0], value)),
    },
  });
}
</script>
<template>
  <section class="filter-controls">
    <h2>{{ t("filterStudio.menuEntry") }}</h2>
    <label class="field" :for="`${id}-zh`"
      ><span>{{ t("filterStudio.zhName") }}</span
      ><input
        :id="`${id}-zh`"
        class="ui-input"
        :value="names.zh"
        maxlength="80"
        :disabled="busy"
        @input="
          emit('names', {
            ...names,
            zh: ($event.target as HTMLInputElement).value,
          })
        "
    /></label>
    <label class="field" :for="`${id}-en`"
      ><span>{{ t("filterStudio.enName") }}</span
      ><input
        :id="`${id}-en`"
        class="ui-input"
        :value="names.en"
        maxlength="80"
        :disabled="busy"
        @input="
          emit('names', {
            ...names,
            en: ($event.target as HTMLInputElement).value,
          })
        "
    /></label>
    <template v-if="entry">
      <h2>{{ t("filterStudio.parameters") }}</h2>
      <label class="field" :for="`${id}-base`"
        ><span>{{ t("filterStudio.base") }}</span
        ><FSelect
          :id="`${id}-base`"
          :model-value="String(entry.base)"
          :options="bases"
          :disabled="busy"
          @update:model-value="
            emit('entry', { ...entry, base: Number($event) })
          "
      /></label>
      <div v-for="key in controls" :key="key" class="parameter">
        <label :for="`${id}-${key}`">{{
          t(`filterStudio.controls.${key}`)
        }}</label
        ><input
          :id="`${id}-${key}`"
          type="range"
          :min="ranges[key][0]"
          :max="ranges[key][1]"
          :step="ranges[key][2]"
          :value="entry.parameters[key]"
          :disabled="busy"
          @input="change(key, ($event.target as HTMLInputElement).value)"
        /><input
          class="ui-input number"
          type="number"
          :aria-label="t(`filterStudio.controls.${key}`)"
          :min="ranges[key][0]"
          :max="ranges[key][1]"
          :step="ranges[key][2]"
          :value="entry.parameters[key]"
          :disabled="busy"
          @change="change(key, ($event.target as HTMLInputElement).value)"
        />
      </div>
      <button
        class="ui-btn"
        :disabled="busy"
        @click="emit('entry', { ...entry, parameters: { ...defaults } })"
      >
        {{ t("filterStudio.reset") }}
      </button>
    </template>
    <p v-else class="ui-hint">{{ t("filterStudio.originalHint") }}</p>
  </section>
</template>
<style scoped>
/* Hallmark · Workbench · design.md */
.filter-controls {
  padding: 12px;
  min-width: 0;
  overflow: auto;
  border-inline-start: 1px solid var(--border);
}
h2 {
  margin: 0 0 12px;
  font-size: var(--text-section, 14px);
  font-weight: 600;
}
h2:not(:first-child) {
  margin-block-start: 20px;
}
.field {
  display: grid;
  grid-template-columns: 90px minmax(0, 1fr);
  gap: 8px;
  align-items: center;
  margin-block: 8px;
  font-size: var(--text-body, 13px);
}
.field span,
.parameter label {
  white-space: nowrap;
}
.parameter {
  display: grid;
  grid-template-columns: 90px minmax(40px, 1fr) 60px;
  align-items: center;
  gap: 8px;
  margin-block: 10px;
  font-size: var(--text-caption, 12px);
}
input[type="range"] {
  width: 100%;
  min-width: 0;
  accent-color: var(--primary);
}
.number {
  padding-inline: 4px;
  font-family: var(--font-mono);
}
</style>
