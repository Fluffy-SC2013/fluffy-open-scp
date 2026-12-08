<script setup lang="ts">
import { computed } from "vue";
import { useI18n } from "vue-i18n";
import { Stepper, StepperItem, StepperTrigger, StepperIndicator, StepperTitle, StepperDescription, StepperSeparator } from "@/components/ui/stepper";
import type { AuthoringStep } from "@/lib/studio/projectAuthoringSteps";
import type { WorkflowTarget } from "@/lib/studio/projectWorkflow";
const props = defineProps<{ steps: AuthoringStep[]; disabled?: boolean }>();
const emit = defineEmits<{ navigate: [target: WorkflowTarget] }>();
const { t } = useI18n();
const current = computed(() => {
  const index = props.steps.findIndex(step => !step.saved);
  return index < 0 ? props.steps.length : index + 1;
});
</script>

<template>
  <Stepper class="authoring-steps" :model-value="current" :linear="false" :aria-label="t('studioWorkflow.steps.label')">
    <StepperItem v-for="(step, index) in steps" :key="step.id" :step="index + 1" :completed="step.saved" :disabled="disabled" class="authoring-step" :data-step="step.id">
      <StepperTrigger class="authoring-trigger" @click="emit('navigate', step.target)" @keydown.enter.prevent="emit('navigate', step.target)" @keydown.space.prevent="emit('navigate', step.target)">
        <StepperIndicator class="authoring-indicator" />
        <span class="authoring-copy">
          <StepperTitle class="authoring-title">{{ t(`studioWorkflow.steps.${step.id}.title`) }}</StepperTitle>
          <span class="authoring-meta">{{ t(step.optional ? 'studioWorkflow.steps.optional' : 'studioWorkflow.steps.required') }}<span v-if="step.saved"> · {{ t('studioWorkflow.steps.saved') }}</span></span>
          <StepperDescription class="authoring-description">{{ t(`studioWorkflow.steps.${step.id}.hint`) }}</StepperDescription>
        </span>
      </StepperTrigger>
      <StepperSeparator v-if="index < steps.length - 1" class="authoring-separator" />
    </StepperItem>
  </Stepper>
</template>

<style scoped>
.authoring-steps { display: grid; grid-template-columns: repeat(v-bind('steps.length'), minmax(0, 1fr)); gap: var(--space-lg); padding-block: var(--space-md); }
.authoring-step { min-inline-size: 0; align-items: start; padding: 0; text-align: start; }
.authoring-trigger { position: relative; z-index: 1; display: flex; flex-direction: column; align-items: start; justify-content: start; gap: var(--space-md); inline-size: 100%; padding: var(--space-sm); text-align: start; color: var(--foreground); border-radius: var(--radius-md); }
.authoring-trigger:hover:not(:disabled) { background: var(--surface-hover); }
.authoring-trigger:disabled { cursor: default; opacity: .55; }
.authoring-indicator { background: var(--background); border-color: var(--border); color: var(--muted-foreground); font-size: var(--text-caption); }
.authoring-step[data-state="active"] .authoring-indicator, .authoring-step[data-state="completed"] .authoring-indicator { background: var(--primary); border-color: var(--primary); color: var(--primary-foreground); }
.authoring-step[data-state="completed"] .authoring-separator { background: var(--primary); }
.authoring-copy { display: grid; gap: var(--space-xs); }
.authoring-title { font-size: var(--text-body); line-height: var(--line-ui); }
.authoring-meta, .authoring-description { color: var(--muted-foreground); font-size: var(--text-caption); line-height: var(--line-ui); }
.authoring-separator { position: absolute; inset-inline-start: 44px; inset-inline-end: calc(-1 * var(--space-lg)); inset-block-start: 18px; inline-size: auto; margin: 0; background: var(--border); }
@media (max-width: 760px) {
  .authoring-steps { grid-template-columns: minmax(0, 1fr); gap: var(--space-sm); }
  .authoring-trigger { flex-direction: row; gap: var(--space-md); }
  .authoring-separator { inset-inline-start: 17px; inset-inline-end: auto; inset-block-start: 38px; inset-block-end: calc(-1 * var(--space-sm)); inline-size: 2px; block-size: auto; }
}
</style>
