<script setup lang="ts">
import FButton from "@/components/ui/FButton.vue";
import { useI18n } from "vue-i18n";
import { stripKinds, stripWidths, type StripKind } from "./roadDraft";

const emit = defineEmits<{
  add: [kind: StripKind];
  dragStrip: [event: PointerEvent, kind: StripKind];
}>();
defineProps<{ widths?: Record<StripKind, number> }>();
const { t } = useI18n();
</script>

<template>
  <section class="library" :aria-label="t('roadAsset.components.title')">
    <strong>{{ t("roadAsset.components.title") }}</strong>
    <FButton
      variant="secondary"
      v-for="kind in stripKinds"
      :key="kind"
      type="button"
      @pointerdown="emit('dragStrip', $event, kind)"
      @keydown.enter.prevent="emit('add', kind)"
      @keydown.space.prevent="emit('add', kind)"
    >
      <span>{{ t(`roadAsset.strips.${kind}`) }}</span>
      <small>{{
        t("roadAsset.metres", { width: widths?.[kind] ?? stripWidths[kind] })
      }}</small>
    </FButton>
  </section>
</template>

<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.library {
  display: grid;
  gap: 5px;
  padding: var(--space-md);
  font-size: var(--text-caption);
}
strong {
  margin-block-end: 3px;
}
button {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: var(--space-md);
  padding: 7px 9px;
  border: 1px solid var(--border);
  background: var(--surface-elevated);
  border-radius: 4px;
  color: var(--foreground);
  cursor: grab;
  touch-action: none;
  user-select: none;
  text-align: start;
}
small {
  color: var(--muted-foreground);
  white-space: nowrap;
}
</style>
