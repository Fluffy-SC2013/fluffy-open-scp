<script setup lang="ts">
import { useI18n } from "vue-i18n";
import FSelect from "@/components/ui/FSelect.vue";
import { algorithms, type NoiseSettings } from "./mapGeneration";
const model = defineModel<NoiseSettings>({ required: true });
defineProps<{ disabled?: boolean; hideAlgorithm?: boolean }>();
const { t } = useI18n();
const fields = [
  { key: "octaves", min: 1, max: 8, step: 1 },
  { key: "persistence", min: 0, max: 1, step: 0.05 },
  { key: "lacunarity", min: 1, max: 4, step: 0.1 },
  { key: "warp", min: 0, max: 2, step: 0.05 },
  { key: "offset", min: -1, max: 1, step: 0.05 },
] as const;
</script>
<template>
  <div class="noise-parameters">
    <label v-if="!hideAlgorithm"
      >{{ t("mapGeneration.algorithm")
      }}<FSelect
        :model-value="model.algorithm"
        :disabled="disabled"
        :aria-label="t('mapGeneration.algorithm')"
        :options="
          algorithms.map((value) => ({
            value,
            label: t(`mapGeneration.algorithms.${value}`),
          }))
        "
        @update:model-value="
          model = { ...model, algorithm: $event as NoiseSettings['algorithm'] }
        "
    /></label>
    <template v-for="field in fields" :key="field.key">
      <label
        v-if="
          !['octaves', 'persistence', 'lacunarity'].includes(field.key) ||
          ['fbm', 'ridged'].includes(model.algorithm)
        "
      >
        {{ t(`mapGeneration.${field.key}`) }}
        <input
          type="number"
          :disabled="disabled"
          :min="field.min"
          :max="field.max"
          :step="field.step"
          :value="model[field.key]"
          @change="
            model = {
              ...model,
              [field.key]: Number(($event.target as HTMLInputElement).value),
            }
          "
        />
      </label>
    </template>
  </div>
</template>
<style scoped>
.noise-parameters {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(140px, 1fr));
  gap: 12px;
}
label {
  display: flex;
  flex-direction: column;
  gap: 6px;
  font-size: 12px;
  color: var(--muted-foreground);
  min-width: 0;
}
input {
  width: 100%;
  box-sizing: border-box;
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  padding: 7px;
  color: var(--foreground);
}
input:focus-visible {
  outline: 2px solid var(--primary);
  outline-offset: 2px;
}
</style>
