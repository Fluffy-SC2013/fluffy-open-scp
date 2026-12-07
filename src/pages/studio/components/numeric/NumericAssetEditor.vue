<script setup lang="ts">
import { computed } from "vue";
import { useI18n } from "vue-i18n";
import type { NumericAsset } from "./numericProject";
import NumericParameterField from "./NumericParameterField.vue";
const props = defineProps<{ asset: NumericAsset; disabled: boolean }>();
const emit = defineEmits<{ patch: [field: string, value: number]; reset: []; remove: []; back: [] }>();
const { t } = useI18n();
const groups = computed(() => [...new Set(props.asset.fields.map(field => field.group))].map(group => ({
  id: group, fields: props.asset.fields.filter(field => field.group === group),
})));
function changed(group: string) { return props.asset.fields.filter(f => f.group === group && props.asset.edits[f.id] !== undefined && props.asset.edits[f.id] !== f.original).length; }
</script>

<template>
  <section class="asset-editor" :aria-label="asset.name">
    <header class="editor-heading"><button type="button" @click="emit('back')">{{ t('numericStudio.back') }}</button><h2>{{ asset.name }}</h2><button type="button" :disabled="disabled || !Object.keys(asset.edits).length" @click="emit('reset')">{{ t('numericStudio.resetAsset') }}</button></header>
    <p v-if="asset.reason" class="mapping-notice" role="status">{{ t(`numericStudio.reasons.${asset.reason}`) }}</p>
    <p v-else-if="!asset.fields.length" class="mapping-notice" role="status">{{ t('numericStudio.noFields') }}</p>
    <details v-for="group in groups" :key="group.id" class="parameter-group" open>
      <summary>{{ t(`numericStudio.groups.${group.id}`) }} <span class="numeric-muted">{{ t('numericStudio.modified', { count: changed(group.id) }) }}</span></summary>
      <NumericParameterField v-for="field in group.fields" :key="field.id" :field="field" :value="asset.edits[field.id]" :disabled="disabled" @change="emit('patch', field.id, $event)" />
    </details>
    <details class="parameter-group"><summary>{{ t('numericStudio.sourceDetails') }}</summary><dl><dt>{{ t('numericStudio.inputResource') }}</dt><dd class="mono">{{ asset.input }}</dd><template v-if="asset.core"><dt>{{ t('numericStudio.writeTarget') }}</dt><dd class="mono">{{ asset.core }}</dd></template></dl></details>
    <footer><button type="button" :disabled="disabled" @click="emit('remove')">{{ t('numericStudio.remove') }}</button><span class="numeric-muted">{{ t('numericStudio.removeHint') }}</span></footer>
  </section>
</template>

<style scoped>
/* Hallmark · pre-emit critique: P4 H4 E4 S5 R5 V4 · design.md */
.asset-editor { max-inline-size: 1000px; margin-inline: auto; display: grid; gap: var(--space-lg); }
.editor-heading { display: flex; flex-wrap: wrap; align-items: center; gap: var(--space-md); }
h2 { flex: 1; min-inline-size: 0; overflow-wrap: anywhere; margin: 0; font-size: var(--text-body); }
.parameter-group { border: 1px solid var(--border); border-radius: var(--radius-sm); }
summary { cursor: pointer; padding: var(--space-md); font-weight: 500; }
summary:hover { background: var(--surface-hover); }
summary span { margin-inline-start: var(--space-md); }
dl { margin: var(--space-md); display: grid; gap: var(--space-sm); }
dd { margin: 0 0 var(--space-sm); overflow-wrap: anywhere; }
.mapping-notice { margin: 0; padding: var(--space-lg); background: var(--surface-elevated); border-inline-start: 2px solid var(--primary); }
footer { display: flex; flex-wrap: wrap; align-items: center; gap: var(--space-md); }
</style>
