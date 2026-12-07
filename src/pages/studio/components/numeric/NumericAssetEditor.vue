<script setup lang="ts">
import { computed } from "vue";
import { useI18n } from "vue-i18n";
import type { NumericAsset } from "./numericProject";
import NumericParameterField from "./NumericParameterField.vue";
import ShiftScheduleSlider from "../asset/ShiftScheduleSlider.vue";
const props = defineProps<{ asset: NumericAsset; disabled: boolean }>();
const emit = defineEmits<{ patch: [field: string, value: number]; reset: []; remove: []; back: []; refresh: [] }>();
const { t } = useI18n();
const groups = computed(() => [...new Set([...props.asset.fields, ...(props.asset.pendingFields ?? [])].map(field => field.group))].map(group => ({
  id: group, fields: props.asset.fields.filter(field => field.group === group), pending: (props.asset.pendingFields ?? []).filter(field => field.group === group),
})));
function changed(group: string) { return props.asset.fields.filter(f => f.group === group && props.asset.edits[f.id] !== undefined && props.asset.edits[f.id] !== f.original).length; }
const scheduleFields = computed(() => props.asset.fields.filter(field => /^shift[0-7]$/.test(field.id)).sort((a, b) => a.id.localeCompare(b.id)));
const schedule = computed(() => scheduleFields.value.map(field => props.asset.edits[field.id] ?? field.original));
function updateSchedule(values: number[]) { scheduleFields.value.forEach((field, index) => emit('patch', field.id, values[index]!)); }
const pendingSchedule = computed(() => (props.asset.pendingFields ?? []).filter(field => /^shift[0-7]$/.test(field.id)).sort((a, b) => a.id.localeCompare(b.id)));
const readableSchedule = computed(() => pendingSchedule.value.length === 8 && pendingSchedule.value.every(field => typeof field.original === 'number' && Number.isInteger(field.original) && field.original >= 0));
</script>

<template>
  <section class="asset-editor" :aria-label="asset.name">
    <header class="editor-heading"><button type="button" @click="emit('back')">{{ t('numericStudio.back') }}</button><h2>{{ asset.name }}</h2><button type="button" :disabled="disabled" @click="emit('refresh')">{{ t('numericStudio.refresh') }}</button><button type="button" :disabled="disabled || !Object.keys(asset.edits).length" @click="emit('reset')">{{ t('numericStudio.resetAsset') }}</button></header>
    <p v-if="asset.resourceInfo" class="numeric-muted">{{ t('numericStudio.resourceRead', asset.resourceInfo) }} <span v-if="asset.core" class="mono">{{ asset.core }}</span></p>
    <p v-if="asset.reason" class="mapping-notice" role="status">{{ t(`numericStudio.reasons.${asset.reason}`) }}</p>
    <p v-else-if="!asset.fields.length" class="mapping-notice" role="status">{{ t('numericStudio.noFields') }}</p>
    <details v-for="group in groups" :key="group.id" class="parameter-group" :open="group.fields.length > 0 || group.id === 'costs'">
      <summary>{{ t(`numericStudio.groups.${group.id}`) }} <span class="numeric-muted">{{ group.fields.length ? t('numericStudio.modified', { count: changed(group.id) }) : t('numericStudio.comingSoon') }}</span></summary>
      <NumericParameterField v-for="field in group.fields.filter(field => !/^shift[0-7]$/.test(field.id))" :key="field.id" :field="field" :value="asset.edits[field.id]" :disabled="disabled" @change="emit('patch', field.id, $event)" />
      <div v-if="group.id === 'labor' && scheduleFields.length === 8" class="schedule-fields">
        <h3>{{ t('numericStudio.schedule') }}</h3>
        <ShiftScheduleSlider :schedule="schedule" :disabled="disabled" @update:schedule="updateSchedule" />
        <details><summary>{{ t('numericStudio.shiftCounts') }}</summary><NumericParameterField v-for="field in scheduleFields" :key="field.id" :field="field" :value="asset.edits[field.id]" :disabled="disabled" @change="emit('patch', field.id, $event)" /></details>
      </div>
      <NumericParameterField v-for="field in group.pending.filter(field => !/^shift[0-7]$/.test(field.id))" :key="field.id" :field="field" :disabled="true" pending />
      <div v-if="group.id === 'labor' && pendingSchedule.length" class="schedule-fields pending-schedule">
        <h3>{{ t('numericStudio.schedule') }} <span class="numeric-muted">{{ t('numericStudio.comingSoon') }}</span></h3>
        <ShiftScheduleSlider v-if="readableSchedule" :schedule="pendingSchedule.map(field => field.original!)" disabled />
        <p v-else class="numeric-muted">{{ t('numericStudio.scheduleUnavailable') }}</p>
        <details><summary>{{ t('numericStudio.shiftCounts') }}</summary><NumericParameterField v-for="field in pendingSchedule" :key="field.id" :field="field" :disabled="true" pending /></details>
      </div>
    </details>
    <details class="parameter-group"><summary>{{ t('numericStudio.sourceDetails') }}</summary><dl><dt>{{ t('numericStudio.inputResource') }}</dt><dd class="mono">{{ asset.input }}</dd><template v-if="asset.core"><dt>{{ t('numericStudio.writeTarget') }}</dt><dd class="mono">{{ asset.core }}</dd></template></dl></details>
    <details v-if="asset.resourceInfo?.properties.length" class="parameter-group" :open="!asset.core"><summary>{{ t('numericStudio.rawValues') }}</summary><p class="numeric-muted raw-hint">{{ t('numericStudio.rawValuesHint') }}</p><table><thead><tr><th>{{ t('numericStudio.rawHash') }}</th><th>{{ t('numericStudio.rawType') }}</th><th>{{ t('numericStudio.rawValue') }}</th></tr></thead><tbody><tr v-for="field in asset.resourceInfo.properties" :key="field.hash"><td class="mono">{{ field.hash }}</td><td>{{ field.type }}</td><td class="mono">{{ field.value }}</td></tr></tbody></table></details>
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
table { inline-size:100%; border-collapse:collapse; } th, td { text-align:start; padding:var(--space-sm) var(--space-md); border-block-start:1px solid var(--border); } td:last-child { overflow-wrap:anywhere; }
.raw-hint { padding:var(--space-md); }
.schedule-fields { padding: var(--space-md); border-block-start: 1px solid var(--border); }
.schedule-fields h3 { font-size: var(--text-body); font-weight: 500; margin: 0 0 var(--space-md); }
.schedule-fields :deep(.shift-slider) { margin-block-start: var(--space-2xl); }
</style>
