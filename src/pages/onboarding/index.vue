<script setup lang="ts">
import { shallowRef } from "vue";
import { useRouter } from "vue-router";
import FIcon from "@/components/extensions/FIcon.vue";
import FTypography from "@/components/extensions/FTypography.vue";
import SimCityDataSetup from "@/components/game-setup/SimCityDataSetup.vue";
import { directoryError, directoryErrorKey } from "@/lib/directoryError";
import { tauriApi } from "@/api";
const router = useRouter();
const busy = shallowRef(false);
const directoryBusy = shallowRef(false);
const ready = shallowRef(false);
const error = shallowRef("");
async function finish() {
  if (busy.value || directoryBusy.value) return;
  busy.value = true;
  error.value = "";
  try {
    await tauriApi.studio.completeOnboarding();
    await router.replace("/");
  } catch (cause) {
    error.value = directoryErrorKey(cause);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <section class="onboarding">
    <div class="wizard-card">
      <header class="wizard-head">
        <FTypography :header="1" spacing="none">{{ $t('onboarding.title') }}</FTypography>
        <p class="lead">{{ $t('onboarding.description') }}</p>
      </header>
      <article class="step-card">
        <SimCityDataSetup @ready="ready = $event" @busy="directoryBusy = $event" />
        <p class="skip-hint">{{ $t('onboarding.skipHint') }}</p>
      </article>
      <p v-if="error" class="error" role="alert">{{ directoryError(error) }}</p>
      <footer class="wizard-foot">
        <button class="primary" type="button" :disabled="busy || directoryBusy" @click="finish">
          <FIcon name="Check" :size="13" aria-label="" />
          {{ busy ? $t('common.loading') : $t(ready ? 'studioSetup.data.start' : 'studioSetup.data.skip') }}
        </button>
      </footer>
    </div>
  </section>
</template>

<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.onboarding {
  align-items: center;
  background: var(--background);
  display: flex;
  justify-content: center;
  min-height: 100vh;
  padding: var(--space-2xl);
}
.wizard-card {
  background: var(--surface-elevated);
  border: 1px solid var(--border);
  border-radius: var(--radius-lg);
  box-shadow: var(--shadow-md);
  display: grid;
  gap: var(--space-xl);
  max-width: 620px;
  padding: var(--space-2xl);
  width: 100%;
}
.eyebrow {
  color: var(--primary);
  font-size: var(--text-caption);
  font-weight: 600;
  letter-spacing: 0.08em;
  margin: 0 0 8px;
}
.lead {
  color: var(--muted-foreground);
  font-size: var(--text-body);
  margin: 8px 0 0;
}
.step-rail {
  align-items: center;
  display: flex;
  gap: var(--space-md);
}
.dot {
  background: var(--border);
  border-radius: 999px;
  height: 8px;
  transition:
    background 160ms ease,
    width 160ms ease;
  width: 8px;
}
.dot.active {
  background: var(--primary);
  width: 22px;
}
.dot.done {
  background: color-mix(in srgb, var(--primary) 55%, var(--border));
}
.step-count {
  color: var(--subtle-foreground);
  font-size: var(--text-caption);
  margin-inline-start: auto;
}
.step-card {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  display: grid;
  gap: var(--space-md);
  padding: var(--space-xl);
}
.step-card h2 {
  font-size: var(--text-section);
  margin: 0;
}
.step-desc {
  color: var(--muted-foreground);
  font-size: var(--text-caption);
  margin: 0;
}
.path-row {
  align-items: center;
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-md);
}
.path {
  background: var(--surface-elevated);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  flex: 1;
  font-size: var(--text-caption);
  min-height: 32px;
  overflow: hidden;
  padding: var(--space-sm) var(--space-md);
  text-overflow: ellipsis;
  white-space: nowrap;
}
.path.ok {
  border-color: color-mix(in srgb, var(--success) 50%, var(--border));
}
.ok-flag {
  align-items: center;
  color: var(--success);
  display: inline-flex;
  font-size: var(--text-caption);
  gap: var(--space-xs);
}
.pick {
  align-items: center;
  background: var(--primary);
  border: 1px solid var(--primary);
  border-radius: var(--radius-sm);
  color: #fff;
  cursor: pointer;
  display: inline-flex;
  font: inherit;
  font-size: var(--text-caption);
  gap: var(--space-sm);
  min-height: 32px;
  padding: 0 var(--space-lg);
}
.candidates {
  display: grid;
  gap: var(--space-sm);
}
.candidates-label {
  color: var(--subtle-foreground);
  font-size: var(--text-micro);
  letter-spacing: 0.08em;
  margin: 4px 0 0;
  text-transform: uppercase;
}
.candidate {
  align-items: center;
  background: var(--surface-elevated);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  color: var(--foreground);
  cursor: pointer;
  display: flex;
  font: inherit;
  font-size: var(--text-caption);
  gap: var(--space-md);
  min-height: 32px;
  padding: var(--space-xs) var(--space-md);
  text-align: start;
}
.candidate:hover:not(:disabled) {
  background: var(--surface-hover);
}
.candidate:disabled {
  cursor: not-allowed;
  opacity: 0.6;
}
.candidate code {
  flex: 1;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.candidate small {
  color: var(--warning);
}
.skip-hint {
  color: var(--subtle-foreground);
  font-size: var(--text-caption);
  margin: 0;
}
.error {
  color: var(--danger);
  font-size: var(--text-caption);
  margin: 0;
  overflow-wrap: anywhere;
}
.wizard-foot {
  align-items: center;
  display: flex;
  gap: var(--space-md);
}
.spacer {
  flex: 1;
}
.ghost,
.primary {
  align-items: center;
  border-radius: var(--radius-sm);
  cursor: pointer;
  display: inline-flex;
  font: inherit;
  font-size: var(--text-caption);
  gap: var(--space-sm);
  min-height: 32px;
  padding: 0 var(--space-xl);
}
.ghost {
  background: transparent;
  border: 1px solid var(--border);
  color: var(--muted-foreground);
}
.ghost:disabled {
  cursor: not-allowed;
  opacity: 0.5;
}
.primary {
  background: var(--primary);
  border: 1px solid var(--primary);
  color: #fff;
}
</style>
