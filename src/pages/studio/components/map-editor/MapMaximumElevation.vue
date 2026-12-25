<script setup lang="ts">
import { computed, shallowRef } from "vue";
import { useI18n } from "vue-i18n";
import { Switch } from "@/components/ui/switch";
import type { MapDraft } from "./mapProject";
const draft = defineModel<MapDraft>({ required: true });
const props = defineProps<{ disabled?: boolean; actualMaximum?: number }>();
const { t } = useI18n();
const invalid = shallowRef(false);
const enabled = computed(
  () => draft.value.generation.maxElevation !== undefined,
);
function update(maxElevation: number | undefined) {
  draft.value = {
    ...draft.value,
    generation: { ...draft.value.generation, maxElevation },
  };
}
function enable(value: boolean) {
  invalid.value = false;
  update(
    value
      ? Math.max(
          -1024,
          Math.min(1024, Math.round((props.actualMaximum ?? 1024) * 100) / 100),
        )
      : undefined,
  );
}
function change(event: Event) {
  const input = event.target as HTMLInputElement;
  const value = input.valueAsNumber;
  invalid.value = !Number.isFinite(value) || value < -1024 || value > 1024;
  if (!invalid.value) update(value);
}
const aboveSea = computed(
  () =>
    Math.round(
      ((draft.value.generation.maxElevation ?? 1024) - draft.value.seaLevel) *
        100,
    ) / 100,
);
</script>
<template>
  <section class="mapui-span maximum-elevation">
    <label class="mapui-field mapui-switch"
      >{{ t("mapEditor.limitMaximumElevation") }}
      <Switch
        :model-value="enabled"
        :disabled="disabled"
        :aria-label="t('mapEditor.limitMaximumElevation')"
        @update:model-value="enable"
      />
    </label>
    <template v-if="enabled">
      <label class="mapui-field"
        >{{ t("mapEditor.maximumElevation") }}
        <input
          type="number"
          min="-1024"
          max="1024"
          step="1"
          :value="draft.generation.maxElevation"
          :disabled="disabled"
          :aria-label="t('mapEditor.maximumElevation')"
          :aria-invalid="invalid"
          @change="change"
        />
      </label>
      <p class="mapui-hint" role="status">
        {{ t("mapEditor.maximumAboveSea", { height: aboveSea }) }}
      </p>
      <p v-if="invalid" role="alert" class="mapui-hint">
        {{ t("mapEditor.invalidMaximumElevation") }}
      </p>
    </template>
    <p class="mapui-hint">{{ t("mapEditor.maximumElevationHint") }}</p>
  </section>
</template>
<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.maximum-elevation {
  display: grid;
  gap: var(--space-md);
}
</style>
