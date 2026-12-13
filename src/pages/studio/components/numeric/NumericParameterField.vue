<script setup lang="ts">
import { computed, useId } from "vue";
import { useI18n } from "vue-i18n";
import type { NumericField, UpcomingNumericField } from "./numericProject";
const props = defineProps<{ field: NumericField | UpcomingNumericField; value?: number; disabled: boolean; pending?: boolean }>();
const emit = defineEmits<{ change: [value: number] }>();
const { t } = useI18n();
const id = useId();
const current = computed(() => props.value ?? props.field.original);
const limits = computed(() => 'minimum' in props.field ? props.field : null);
const invalid = computed(() => Boolean(!props.pending && (typeof current.value !== 'number' || !Number.isFinite(current.value) || (current.value !== props.field.original
  && limits.value && (current.value < limits.value.minimum || current.value > limits.value.maximum || !Number.isInteger(current.value))))));
function input(event: Event) { if (!props.pending && !props.disabled) emit('change', (event.target as HTMLInputElement).valueAsNumber); }
</script>

<template>
  <div class="parameter-row" :class="{ upcoming: pending }">
    <label :for="id">{{ t(`numericStudio.fields.${field.id}`) }}</label>
    <span class="numeric-muted">{{ field.original === null ? t('numericStudio.notRead') : t('numericStudio.original', { value: field.original }) }}</span>
    <div class="parameter-input">
      <span v-if="pending" :id="`${id}-upcoming`" class="upcoming-tag">{{ t('numericStudio.comingSoon') }}</span>
      <input :id="id" type="number" :value="typeof current === 'number' && Number.isFinite(current) ? current : ''" :placeholder="pending ? t('numericStudio.unknownValue') : undefined" :min="limits?.minimum" :max="limits ? Math.max(limits.maximum, field.original ?? 0) : undefined" :step="limits?.step ?? 1" :disabled="disabled || pending" :aria-invalid="invalid" :aria-describedby="pending ? `${id}-upcoming` : invalid ? `${id}-error` : undefined" @input="input" />
    </div>
    <button v-if="!pending" type="button" :disabled="disabled || value === undefined" @click="typeof field.original === 'number' && emit('change', field.original)">{{ t('numericStudio.reset') }}</button>
    <p v-if="invalid" :id="`${id}-error`" class="numeric-error">{{ t('numericStudio.errors.value') }}</p>
  </div>
</template>

<style scoped>
/* Hallmark · pre-emit critique: P4 H4 E4 S5 R5 V4 · design.md */
.parameter-row { display: grid; grid-template-columns: minmax(0, 1fr) auto 130px auto; align-items: center; gap: var(--space-md); padding: var(--space-md); border-block-start: 1px solid var(--border); }
p { grid-column: 1 / -1; margin: 0; }
.parameter-input { position: relative; min-inline-size: 0; }
.upcoming .parameter-input { padding-block-start: var(--space-md); }
.parameter-row.upcoming { grid-template-columns: minmax(0, 1fr) auto 180px; }
.upcoming-tag { position: absolute; inset-inline-end: var(--space-xs); inset-block-start: 0; z-index: 1; white-space: nowrap; border: 1px solid var(--border); border-radius: var(--radius-sm); padding-inline: var(--space-xs); background: var(--surface-hover); color: var(--muted-foreground); font-size: var(--text-caption); line-height: 16px; }
@media(max-width: 600px) { .parameter-row, .parameter-row.upcoming { grid-template-columns: minmax(0, 1fr) auto; } .parameter-input { grid-column: 1; } }
</style>
