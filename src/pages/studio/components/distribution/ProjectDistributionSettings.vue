<script setup lang="ts">
import { computed, shallowRef, toRef, useId, watch } from "vue";
import { useI18n } from "vue-i18n";
import FIcon from "@/components/extensions/FIcon.vue";
import { Switch } from "@/components/ui/switch";
import { tauriApi } from "@/api";
import type { ModPresentation } from "@/api/distribution";
import ModPresentationForm from "./ModPresentationForm.vue";
import { useDistribution } from "./useDistribution";
import { useDistributionAutosave } from "./useDistributionAutosave";
import { useToast } from "@/composables/useToast";
import {
  deploymentDirectoryError,
  modVersionError,
} from "./settingsValidation";
const props = defineProps<{ project: string }>();
const { t } = useI18n();
const switchId = useId();
const versionId = useId();
const versionHintId = useId();
const version = shallowRef("0.1.0");
const versionIssue = computed(() => modVersionError(version.value));
const deploymentId = useId();
const deploymentHintId = useId();
const saveId = useId();
const saveHintId = useId();
const { state, error } = useDistribution(toRef(props, "project"));
const enabled = shallowRef(true);
const directory = shallowRef("");
const saveDirectory = shallowRef("");
const presentation = shallowRef<ModPresentation>({ avatar: null, gallery: [] });
const uploading = shallowRef(false);
const hydrating = shallowRef(true);
const toast = useToast();
const draft = computed(() => ({
  version: version.value,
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
/** Field-level messages mirror the autosave gate so each input explains itself. */
const deploymentIssue = computed(() =>
  deploymentDirectoryError(directory.value),
);
const saveIssue = computed(() => deploymentDirectoryError(saveDirectory.value));
watch(state, (next, previous) => {
  if (next && !previous) {
    hydrating.value = true;
    enabled.value = next.enabled;
    version.value = next.version ?? "0.1.0";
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
  <article class="ui-card">
    <header class="ui-card-head">
      <div class="ui-card-title">
        <div>
          <h2>{{ t("distribution.settingsTitle") }}</h2>
          <p>{{ t("distribution.settingsHint") }}</p>
        </div>
      </div>
    </header>

    <div class="ui-card-body">
      <div class="ui-form-grid">
        <div class="ui-switch-row">
          <div>
            <strong>{{ t("distribution.enabledLabel") }}</strong>
            <span class="ui-hint">{{ t("distribution.enabledHint") }}</span>
          </div>
          <Switch
            :id="switchId"
            v-model="enabled"
            :disabled="!state"
            :aria-label="t('distribution.enabledLabel')"
          />
        </div>

        <div class="ui-field portable-targets">
          <strong class="ui-label">{{
            t("distribution.portableTargetsLabel")
          }}</strong>
          <p class="ui-hint">{{ t("distribution.portableTargetsHint") }}</p>
        </div>
        <details class="ui-field local-install-settings">
          <summary>{{ t("distribution.localInstallTitle") }}</summary>
          <p class="ui-hint">{{ t("distribution.localInstallHint") }}</p>
          <div class="ui-form-grid">
            <div class="ui-field ui-span-6">
              <label class="ui-label" :for="deploymentId">{{
                t("distribution.directoryLabel")
              }}</label>
              <div class="ui-input-group">
                <input
                  :id="deploymentId"
                  v-model="directory"
                  class="ui-input"
                  type="text"
                  :aria-invalid="!!deploymentIssue"
                  :aria-describedby="deploymentHintId"
                  :disabled="!state"
                  :placeholder="t('distribution.directoryPlaceholder')"
                />
                <button
                  type="button"
                  class="ui-btn"
                  :disabled="!state"
                  @click="pickDirectory"
                >
                  <FIcon name="FolderOpen" :size="14" aria-label="" />
                  {{ t("distribution.chooseDirectory") }}
                </button>
              </div>
              <p
                :id="deploymentHintId"
                :class="deploymentIssue ? 'ui-error' : 'ui-hint'"
              >
                {{ t(deploymentIssue || "distribution.directoryHint") }}
              </p>
            </div>

            <div class="ui-field ui-span-6">
              <label class="ui-label" :for="saveId">{{
                t("distribution.saveDirectoryLabel")
              }}</label>
              <div class="ui-input-group">
                <input
                  :id="saveId"
                  v-model="saveDirectory"
                  class="ui-input"
                  type="text"
                  :aria-invalid="!!saveIssue"
                  :aria-describedby="saveHintId"
                  :disabled="!state"
                />
                <button
                  type="button"
                  class="ui-btn"
                  :disabled="!state"
                  @click="pickSaveDirectory"
                >
                  <FIcon name="FolderOpen" :size="14" aria-label="" />
                  {{ t("distribution.chooseSaveDirectory") }}
                </button>
              </div>
              <p :id="saveHintId" :class="saveIssue ? 'ui-error' : 'ui-hint'">
                {{ t(saveIssue || "distribution.saveDirectoryHint") }}
              </p>
            </div>
          </div>
        </details>
        <div class="ui-field ui-span-6">
          <label class="ui-label" :for="versionId">{{
            t("distribution.versionLabel")
          }}</label>
          <input
            :id="versionId"
            v-model="version"
            class="ui-input"
            type="text"
            :disabled="!state"
            :aria-invalid="!!versionIssue"
            :aria-describedby="versionHintId"
            placeholder="1.2.0"
            autocomplete="off"
          />
          <p :id="versionHintId" :class="versionIssue ? 'ui-error' : 'ui-hint'">
            {{ t(versionIssue || "distribution.versionHint") }}
          </p>
        </div>
      </div>

      <ModPresentationForm
        v-model="presentation"
        :project="project"
        :disabled="!state"
        @busy="uploading = $event"
      />
    </div>

    <footer class="ui-card-foot">
      <div class="ui-foot-status">
        <p class="ui-hint" role="status">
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
        <p v-if="error" class="ui-error" role="alert">
          {{ t("distribution.settingsFailed", { detail: error }) }}
        </p>
      </div>
      <button
        v-if="error"
        type="button"
        class="ui-btn"
        :disabled="busy || !!validation"
        @click="retry"
      >
        {{ t("distribution.retrySave") }}
      </button>
    </footer>
  </article>
</template>

<style scoped>
.local-install-settings > summary {
  cursor: pointer;
  font-weight: 600;
}
.local-install-settings[open] > summary {
  margin-bottom: 8px;
}
.local-install-settings > .ui-form-grid {
  margin-top: 12px;
}
</style>
