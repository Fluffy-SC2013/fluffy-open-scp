<script setup lang="ts">
import { computed, shallowRef, toRef, useId, watch } from "vue";
import { useI18n } from "vue-i18n";
import { Switch } from "@/components/ui/switch";
import { tauriApi } from "@/api";
import type { ModPresentation } from "@/api/distribution";
import ModPresentationForm from "./ModPresentationForm.vue";
import { useDistribution } from "./useDistribution";
import { useDistributionAutosave } from "./useDistributionAutosave";
import { useToast } from "@/composables/useToast";
const props = defineProps<{ project: string }>();
const { t } = useI18n();
const switchId = useId();
const { state, error } = useDistribution(toRef(props, "project"));
const enabled = shallowRef(true);
const directory = shallowRef("");
const saveDirectory = shallowRef("");
const presentation = shallowRef<ModPresentation>({ avatar: null, gallery: [] });
const uploading = shallowRef(false);
const hydrating = shallowRef(true);
const toast = useToast();
const directoryId = useId();
const draft = computed(() => ({
  enabled: enabled.value,
  deploymentDirectory: directory.value,
  saveDirectory: saveDirectory.value || undefined,
  presentation: presentation.value,
}));
const {
  saving: busy,
  saved,
  dirty,
  validation,
  retry,
} = useDistributionAutosave(
  toRef(props, "project"),
  draft,
  state,
  error,
  hydrating,
);
watch(state, (next, previous) => {
  if (next && !previous) {
    hydrating.value = true;
    enabled.value = next.enabled;
    directory.value = next.deploymentDirectory;
    saveDirectory.value = next.saveDirectory ?? "";
    presentation.value = next.presentation ?? { avatar: null, gallery: [] };
    hydrating.value = false;
  }
});
async function pickSaveDirectory() {
  try {
    const selected = await tauriApi.workspace.pickDirectory(
      t("distribution.chooseSaveDirectory"),
    );
    if (selected) saveDirectory.value = selected;
  } catch (cause) {
    error.value = String(cause);
    toast.error(t("distribution.settingsFailed", { detail: error.value }));
  }
}
async function pickDirectory() {
  try {
    const selected = await tauriApi.workspace.pickDirectory(
      t("distribution.chooseDirectory"),
    );
    if (selected) {
      directory.value = selected;
    }
  } catch (cause) {
    error.value = String(cause);
    toast.error(t("distribution.settingsFailed", { detail: error.value }));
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
          :disabled="!state"
          :aria-label="t('distribution.enabledLabel')"
        />
      </div>
      <label class="directory-field"
        ><span>{{ t("distribution.directoryLabel") }}</span>
        <input
          v-model="directory"
          type="text"
          :aria-invalid="!!validation"
          :aria-describedby="directoryId"
          :disabled="!state"
          :placeholder="t('distribution.directoryPlaceholder')"
        />
      </label>
      <p :id="directoryId" :class="validation ? 'field-error' : 'hint'">
        {{ t(validation || "distribution.directoryHint") }}
      </p>
      <label class="directory-field"
        ><span>{{ t("distribution.saveDirectoryLabel") }}</span
        ><input
          v-model="saveDirectory"
          type="text"
          :disabled="!state"
          :aria-invalid="!!validation"
          :aria-describedby="directoryId"
      /></label>
      <p class="hint">{{ t("distribution.saveDirectoryHint") }}</p>
      <button type="button" :disabled="!state" @click="pickSaveDirectory">
        {{ t("distribution.chooseSaveDirectory") }}
      </button>
      <ModPresentationForm
        v-model="presentation"
        :project="project"
        :disabled="!state"
        @busy="uploading = $event"
      />
      <div class="actions">
        <button type="button" :disabled="!state" @click="pickDirectory">
          {{ t("distribution.chooseDirectory") }}
        </button>
      </div>
      <p role="status">
        {{
          t(
            busy
              ? "distribution.autosaveSaving"
              : dirty
                ? "distribution.autosavePending"
                : saved
                  ? "distribution.autosaveSaved"
                  : "distribution.autosaveHint",
          )
        }}
      </p>
      <button
        v-if="error"
        type="button"
        :disabled="busy || !!validation"
        @click="retry"
      >
        {{ t("distribution.retrySave") }}
      </button>
      <p v-if="error" role="alert">
        {{ t("distribution.settingsFailed", { detail: error }) }}
      </p>
    </div>
  </article>
</template>
<style scoped>
.directory-field input[aria-invalid="true"] {
  border-color: var(--destructive, #f87171);
}
.field-error {
  color: var(--destructive, #f87171);
}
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
