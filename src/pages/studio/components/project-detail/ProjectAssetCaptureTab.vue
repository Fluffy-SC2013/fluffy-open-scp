<script setup lang="ts">
import { buildFailureRecord } from "@/lib/buildFailureRecord";
import { useBuildFeedback } from "../asset/useBuildFeedback";
import { buildStageLabel } from "@/lib/buildStageLabel";
import { computed, shallowRef, useId, watch } from "vue";
import { tauriApi } from "@/api";
import { useI18n } from "vue-i18n";
import FSelect from "@/components/ui/FSelect.vue";
import FButton from "@/components/ui/FButton.vue";
import LogStream from "@/components/runtime-observer/LogStream.vue";
import VehicleInventory from "./VehicleInventory.vue";
import { useAssetCapture } from "./useAssetCapture";

const props = defineProps<{ project: string; projectRoot?: string }>();
const { t, te } = useI18n();
const { buildError } = useBuildFeedback();
const {
  processes,
  targets,
  targetKey,
  pid,
  status,
  busy,
  loading,
  error,
  epoch,
  landValueCapture,
  scan,
  start,
  stop,
} = useAssetCapture(props.project);
const metric = shallowRef("");
const metricLabel = useId();
const metricOptions = computed(() =>
  ["", "vehicles", "workers", "tourists", "lighting", "utilities", "commerce", "economy", "residence", "education", "visitors", "trees", "localBins", "transactions"].map((value) => ({
    value,
    label: t(`assetCapture.filter.${value || "all"}`),
  })),
);
const buildLabel = useId();
const processLabel = useId();
const selection = computed({
  get: () => pid.value?.toString() ?? "",
  set: (value) => {
    pid.value = value ? Number(value) : undefined;
  },
});
const buildOptions = computed(() =>
  targets.value.length
    ? targets.value.map(({ key, label }) => ({ value: key, label }))
    : [{ value: "", label: t("assetCapture.noTarget") }],
);
const processOptions = computed(() =>
  processes.value.length
    ? processes.value.map(({ name, pid }) => ({
        value: String(pid),
        label: `${name} · ${pid}`,
      }))
    : [{ value: "", label: t("assetCapture.noProcess") }],
);
const running = computed(() => Boolean(status.value?.running));
const buildFailure = shallowRef<string | null>(null);
const failedPhase = shallowRef("");
const buildLogUnavailable = shallowRef(false);
watch(() => props.projectRoot, (root, _, onCleanup) => {
  let active = true;
  onCleanup(() => { active = false; });
  buildFailure.value = null;
  failedPhase.value = "";
  buildLogUnavailable.value = false;
  if (!root) return;
  void tauriApi.buildQueue.list(root).then(jobs => {
    const latest = jobs.at(-1);
    if (active && latest?.status === "failed") {
      const record = buildFailureRecord(latest);
      buildFailure.value = record.error;
      failedPhase.value = record.phase ?? "";
    }
  }, () => {
    if (active) buildLogUnavailable.value = true;
  });
}, { immediate: true });
const failure = computed(() => {
  const code = error.value || status.value?.status?.error;
  if (!code) return "";
  const key = `assetCapture.errors.${code}`;
  return te(key) ? t(key) : t("assetCapture.errors.failed", { detail: code });
});
const summary = computed(() => {
  const sample = status.value?.status;
  if (loading.value) return t("assetCapture.loading");
  if (landValueCapture.value && status.value) return t("assetCapture.landValueStatus");
  if (!targets.value.length) return t("assetCapture.noBuild");
  if (!processes.value.length) return t("assetCapture.noProcess");
  if (!status.value) return t("assetCapture.ready");
  if (sample?.stopReason === "asset_record_limit")
    return t("assetCapture.recordLimit");
  if (!sample?.ready)
    return running.value
      ? t("assetCapture.connecting")
      : t("assetCapture.finished");
  return t(running.value ? "assetCapture.live" : "assetCapture.complete", {
    matched: sample.matched,
    tracked: sample.tracked,
    skipped: sample.skippedSamples,
  });
});
</script>

<template>
  <section class="capture-panel" :aria-label="t('assetCapture.title')">
    <p v-if="buildFailure !== null" class="capture-error">
      {{ t("assetCapture.buildFailure") }}
      <span v-if="failedPhase">{{ buildStageLabel(failedPhase, t) }}</span>
      {{ buildError(buildFailure, failedPhase || undefined) }}
    </p>
    <details v-if="buildFailure">
      <summary>{{ t("assetCapture.rawBuildError") }}</summary>
      <pre class="capture-build-detail">{{ buildFailure }}</pre>
    </details>
    <p v-else-if="buildLogUnavailable" class="capture-error">{{ t("assetCapture.buildLogUnavailable") }}</p>
    <div class="capture-controls">
      <div class="capture-field">
        <label :for="buildLabel">{{ t("assetCapture.build") }}</label>
        <FSelect
          :id="buildLabel"
          v-model="targetKey"
          :options="buildOptions"
          :disabled="busy || running || loading || !targets.length"
        />
      </div>
      <div class="capture-field">
        <label :for="processLabel">{{ t("assetCapture.process") }}</label>
        <FSelect
          :id="processLabel"
          v-model="selection"
          :options="processOptions"
          :disabled="busy || running || loading || !processes.length"
        />
      </div>
      <FButton
        variant="secondary"
        :disabled="busy || running || loading"
        @click="scan"
        >{{ t("assetCapture.refresh") }}</FButton
      >
      <FButton
        v-if="running"
        variant="secondary"
        :disabled="busy"
        @click="stop"
        >{{ t("runtimeObserver.stop") }}</FButton
      >
      <FButton
        v-else
        :disabled="busy || loading || !pid || !targetKey"
        @click="start()"
        >{{ t("runtimeObserver.start") }}</FButton
      >
      <FButton v-if="!running" variant="secondary" :disabled="busy || loading || !pid" @click="start(true)">
        {{ t("assetCapture.recordLandValue") }}
      </FButton>
    </div>
    <p class="capture-status" role="status">{{ summary }}</p>
    <p v-if="failure" class="capture-error" role="alert">{{ failure }}</p>
    <VehicleInventory v-if="!landValueCapture" :sample="status?.status" :running="running" />
    <div v-if="!landValueCapture" class="capture-field">
      <label :for="metricLabel">{{ t("assetCapture.metrics") }}</label>
      <FSelect :id="metricLabel" v-model="metric" :options="metricOptions" />
    </div>
    <p v-if="!landValueCapture && metric === 'lighting'" class="capture-status">
      {{ t("assetCapture.lightingHint") }}
      <span v-if="status?.status?.ready">
        {{
          t("assetCapture.controllerCount", {
            count: status.status.controllers,
          })
        }}
      </span>
    </p>
    <p
      v-if="
        !landValueCapture && metric &&
        status?.status?.ready &&
        Number(status.status.matched) > 0 &&
        (status.status.metricCounts as Record<string, number> | undefined)?.[
          metric
        ] === 0
      "
      class="capture-status"
    >
      {{ t("assetCapture.metricUnavailable") }}
    </p>
    <p v-if="(status?.records ?? 0) > 1000" class="capture-status">
      {{ t("assetCapture.displayLimit", { records: status?.records }) }}
    </p>
    <LogStream
:key="epoch" :rows="status?.recent ?? []" :metric="landValueCapture ? '' : metric"
      :skipped-transaction-samples="Number(status?.status?.skippedTransactionSamples ?? 0)" />
  </section>
</template>

<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.capture-panel {
  display: grid;
  gap: var(--space-lg);
  padding-block: var(--space-xl);
  min-inline-size: 0;
}
.capture-controls {
  display: flex;
  flex-wrap: wrap;
  align-items: end;
  gap: var(--space-md);
}
.capture-field {
  display: grid;
  gap: var(--space-xs);
  inline-size: min(280px, 100%);
  font-size: var(--text-caption);
}
.capture-status,
.capture-error {
  margin: 0;
  font-size: var(--text-caption);
}
.capture-status {
  color: var(--muted-foreground);
}
.capture-error {
  color: var(--destructive);
}
.capture-build-detail { white-space: pre-wrap; overflow-wrap: anywhere; font-size: var(--text-caption); }
:focus-visible {
  outline: 2px solid var(--ring);
  outline-offset: 2px;
}
</style>
