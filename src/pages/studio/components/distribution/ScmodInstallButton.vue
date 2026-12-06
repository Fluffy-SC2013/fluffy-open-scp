<script setup lang="ts">
import { computed, shallowRef, toRef } from "vue";
import { useI18n } from "vue-i18n";
import FIcon from "@/components/extensions/FIcon.vue";
import { distributionApi } from "@/api/distribution";
import { useToast } from "@/composables/useToast";
import { useDistribution } from "./useDistribution";
const props = defineProps<{ project: string; building?: boolean }>();
const { t } = useI18n();
const toast = useToast();
const { state, error, refresh } = useDistribution(toRef(props, "project"));
const busy = shallowRef(false);
const available = computed(() =>
  Boolean(
    state.value?.enabled && state.value.installable && state.value.artifact,
  ),
);
const hint = computed(() =>
  error.value
    ? t("distribution.statusFailed")
    : !state.value?.enabled
      ? t("distribution.disabledHint")
      : !state.value.artifact
        ? t("distribution.missingHint")
        : !state.value.installable
          ? t("distribution.archiveOnlyHint")
          : t("distribution.installHint", {
              path: state.value.deploymentDirectory,
            }),
);
async function install() {
  const current = state.value;
  if (!available.value || !current?.artifact || busy.value || props.building)
    return;
  if (
    !window.confirm(
      t("distribution.confirmInstall", { path: current.deploymentDirectory }),
    )
  )
    return;
  busy.value = true;
  try {
    const result = await distributionApi.install(
      props.project,
      current.artifact,
    );
    toast.success(
      t("distribution.installed", {
        count: result.installed.length,
        path: result.directory,
      }),
    );
  } catch (cause) {
    const detail =
      cause && typeof cause === "object" && "message" in cause
        ? String(cause.message)
        : String(cause);
    toast.error(
      t("distribution.installFailed", {
        detail: detail.startsWith("mapEditor.runtime") ? t(detail) : detail,
      }),
    );
  } finally {
    busy.value = false;
    await refresh();
  }
}
</script>
<template>
  <span :title="hint" class="install-action">
    <button
      type="button"
      class="install-button"
      :disabled="!available || busy || building"
      :aria-label="t('distribution.install')"
      :aria-busy="busy"
      @click="install"
    >
      <FIcon :name="busy ? 'Loader2' : 'Download'" :size="13" aria-label="" />
      {{ t(busy ? "distribution.installing" : "distribution.install") }}
    </button>
  </span>
</template>
<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.install-action {
  display: inline-flex;
}
.install-button {
  display: inline-flex;
  align-items: center;
  gap: var(--space-sm);
  padding: 5px var(--space-md);
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  background: var(--surface);
  color: var(--foreground);
  font-size: var(--text-caption);
  cursor: pointer;
}
.install-button:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}
.install-button:focus-visible {
  outline: 2px solid var(--primary);
  outline-offset: 2px;
}
</style>
