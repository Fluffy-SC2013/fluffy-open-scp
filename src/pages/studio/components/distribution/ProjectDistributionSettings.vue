<script setup lang="ts">
import { shallowRef, toRef, useId, watch } from "vue";
import { useI18n } from "vue-i18n";
import { Switch } from "@/components/ui/switch";
import { tauriApi } from "@/api";
import { distributionApi } from "@/api/distribution";
import type { ModPresentation } from "@/api/distribution";
import ModPresentationForm from "./ModPresentationForm.vue";
import { useDistribution, distributionChanged } from "./useDistribution";
const props = defineProps<{ project: string }>();
const { t } = useI18n();
const switchId = useId();
const { state, error, refresh } = useDistribution(toRef(props, "project"));
const enabled = shallowRef(true);
const directory = shallowRef("");
const busy = shallowRef(false);
const saved = shallowRef(false);
const presentation = shallowRef<ModPresentation>({ avatar: null, gallery: [] });
const uploading = shallowRef(false);
watch([enabled, directory, presentation], () => {
  saved.value = false;
});
watch(state, (next, previous) => {
  if (next && !previous) {
    enabled.value = next.enabled;
    directory.value = next.deploymentDirectory;
    presentation.value = next.presentation ?? { avatar: null, gallery: [] };
  }
});
async function pickDirectory() {
  try {
    const selected = await tauriApi.workspace.pickDirectory(
      t("distribution.chooseDirectory"),
    );
    if (selected) {
      directory.value = selected;
      saved.value = false;
    }
  } catch (cause) {
    error.value = String(cause);
  }
}
async function save() {
  if (!state.value || busy.value) return;
  busy.value = true;
  saved.value = false;
  error.value = "";
  try {
    await distributionApi.save({
      project: props.project,
      revision: state.value.revision,
      enabled: enabled.value,
      deploymentDirectory: directory.value.trim(),
      presentation: presentation.value,
    });
    await refresh();
    window.dispatchEvent(new Event(distributionChanged));
    saved.value = true;
  } catch (cause) {
    error.value =
      cause && typeof cause === "object" && "message" in cause
        ? String(cause.message)
        : String(cause);
  } finally {
    busy.value = false;
  }
}
</script>
<template>
  <article class="distribution-card">
    <header>
      <h2>{{ t("distribution.settingsTitle") }}</h2>
      <p>{{ t("distribution.settingsHint") }}</p>
    </header>
    <div class="distribution-form">
      <div class="toggle-row">
        <label :for="switchId">{{ t("distribution.enabledLabel") }}</label>
        <Switch
          :id="switchId"
          v-model="enabled"
          :disabled="busy || !state"
          :aria-label="t('distribution.enabledLabel')"
        />
      </div>
      <label class="directory-field"
        ><span>{{ t("distribution.directoryLabel") }}</span>
        <input
          v-model="directory"
          type="text"
          :disabled="busy || !state"
          :placeholder="t('distribution.directoryPlaceholder')"
        />
      </label>
      <p class="hint">{{ t("distribution.directoryHint") }}</p>
      <ModPresentationForm
        v-model="presentation"
        :project="project"
        :disabled="busy || !state"
        @busy="uploading = $event"
      />
      <div class="actions">
        <button type="button" :disabled="busy || !state" @click="pickDirectory">
          {{ t("distribution.chooseDirectory") }}
        </button>
        <button
          type="button"
          :disabled="busy || uploading || !state"
          @click="save"
        >
          {{ t(busy ? "distribution.saving" : "distribution.save") }}
        </button>
      </div>
      <p v-if="saved" role="status">{{ t("distribution.saved") }}</p>
      <p v-if="error" role="alert">
        {{ t("distribution.settingsFailed", { detail: error }) }}
      </p>
    </div>
  </article>
</template>
<style scoped>
.distribution-card {
  max-width: 560px;
  margin-top: 20px;
  border: 1px solid var(--border);
  border-radius: var(--radius-lg);
  background: var(--surface);
  overflow: hidden;
}
.distribution-card header {
  padding: 16px 18px;
  border-bottom: 1px solid var(--border);
}
.distribution-card h2 {
  margin: 0 0 4px;
  font-size: 15px;
  font-weight: 650;
}
.distribution-card p {
  margin: 0;
  font-size: 12.5px;
  overflow-wrap: anywhere;
}
.distribution-card header p,
.hint {
  color: var(--muted-foreground);
}
.distribution-form {
  display: grid;
  gap: 12px;
  padding: 16px 18px;
}
.toggle-row,
.actions {
  display: flex;
  align-items: center;
  gap: 12px;
  flex-wrap: wrap;
}
.toggle-row {
  justify-content: space-between;
}
.toggle-row label,
.directory-field {
  font-size: 13px;
}
.directory-field {
  display: grid;
  gap: 6px;
}
.directory-field input {
  min-width: 0;
  width: 100%;
  padding: 8px 10px;
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  background: var(--background);
  color: var(--foreground);
}
.actions button {
  padding: 7px 12px;
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  background: var(--background);
  color: var(--foreground);
  cursor: pointer;
}
.actions button:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}
.actions button:focus-visible,
input:focus-visible {
  outline: 2px solid var(--primary);
  outline-offset: 2px;
}
</style>
