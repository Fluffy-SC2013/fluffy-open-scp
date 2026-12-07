<script setup lang="ts">
import { computed, useId } from "vue";
import { useI18n } from "vue-i18n";
import type { NumericField } from "./numericProject";
const props = defineProps<{ field: NumericField; value?: number; disabled: boolean }>();
const emit = defineEmits<{ change: [value: number] }>();
const { t } = useI18n();
const id = useId();
const current = computed(() => props.value ?? props.field.original);
const invalid = computed(() => !Number.isFinite(current.value) || (current.value !== props.field.original
  && (current.value < props.field.minimum || current.value > props.field.maximum || !Number.isInteger(current.value))));
</script>

<template>
  <div class="parameter-row">
    <label :for="id">{{ t(`numericStudio.fields.${field.id}`) }}</label>
    <span class="numeric-muted">{{ t('numericStudio.original', { value: field.original }) }}</span>
    <input :id="id" type="number" :value="Number.isFinite(current) ? current : ''" :min="field.minimum" :max="Math.max(field.maximum, field.original)" :step="field.step" :disabled="disabled" :aria-invalid="invalid" :aria-describedby="invalid ? `${id}-error` : undefined" @input="emit('change', ($event.target as HTMLInputElement).valueAsNumber)" />
    <button type="button" :disabled="disabled || value === undefined" @click="emit('change', field.original)">{{ t('numericStudio.reset') }}</button>
    <p v-if="invalid" :id="`${id}-error`" class="numeric-error">{{ t('numericStudio.errors.value') }}</p>
  </div>
</template>

<style scoped>
/* Hallmark · pre-emit critique: P4 H4 E4 S5 R5 V4 · design.md */
.parameter-row { display: grid; grid-template-columns: minmax(0, 1fr) auto 130px auto; align-items: center; gap: var(--space-md); padding: var(--space-md); border-block-start: 1px solid var(--border); }
p { grid-column: 1 / -1; margin: 0; }
@media(max-width: 600px) { .parameter-row { grid-template-columns: minmax(0, 1fr) auto; } input { grid-column: 1; } }
</style>
