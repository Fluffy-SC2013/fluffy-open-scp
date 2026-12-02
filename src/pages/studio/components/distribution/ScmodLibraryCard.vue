<script setup lang="ts">
import { computed, shallowRef, useId, useTemplateRef } from "vue";
import { useI18n } from "vue-i18n";
import FIcon from "@/components/extensions/FIcon.vue";
import { useToast } from "@/composables/useToast";
import { formatCodeSize } from "../code-support";
import InstalledScmodDetails from "./InstalledScmodDetails.vue";
import {
  useScmodLibrary,
  fileName,
  type ScmodCandidate,
} from "./useScmodLibrary";
import { useScmodDrop } from "./useScmodDrop";
const { t, locale } = useI18n();
const toast = useToast();
const {
  library,
  loading,
  checking,
  installing,
  error,
  candidates,
  refresh,
  acceptPaths,
  pickFiles,
  pickFolder,
  install,
} = useScmodLibrary();
const dropArea = useTemplateRef<HTMLElement>("dropArea");
const { dragging, domDrop } = useScmodDrop(dropArea, acceptPaths);
const selectedKey = shallowRef("");
const detailsId = useId();
const keyOf = (mod: { id: string; directory: string }) =>
  `${mod.directory}\n${mod.id}`;
const selected = computed(() =>
  library.value?.installed.find((mod) => keyOf(mod) === selectedKey.value),
);
const busy = computed(() => Boolean(installing.value) || checking.value);
const translatedError = computed(() =>
  error.value === "scmod_folder_empty"
    ? t("distribution.folderEmpty")
    : error.value === "scmod_batch_limit"
      ? t("distribution.batchLimit")
      : error.value
        ? t("distribution.libraryFailed", { detail: runtimeDetail(error.value) })
        : "",
);
const runtimeDetail = (detail: string | undefined) =>
  detail?.startsWith("mapEditor.runtime") ? t(detail) : detail;
function nameOf(
  manifest: { name: Record<string, string>; id: string } | null | undefined,
  fallback: string,
) {
  return (
    manifest?.name[locale.value] ??
    manifest?.name["en-US"] ??
    Object.values(manifest?.name ?? {})[0] ??
    fallback
  );
}
async function installOne(candidate: ScmodCandidate) {
  if (!candidate.preview || !library.value?.directory) return;
  if (
    !window.confirm(
      t("distribution.confirmImport", {
        name: nameOf(candidate.preview.manifest, fileName(candidate.path)),
        version: candidate.preview.manifest.version,
        id: candidate.preview.manifest.id,
        count: candidate.preview.packageCount,
        path: library.value.directory,
      }),
    )
  )
    return;
  if (await install(candidate))
    toast.success(
      t("distribution.importInstalled", {
        name: nameOf(candidate.preview.manifest, fileName(candidate.path)),
      }),
    );
}
</script>
<template>
  <section
    class="scmod-card ui-glass-card"
    :aria-label="t('distribution.libraryTitle')"
  >
    <header class="card-head">
      <div class="card-brand">
        <span class="card-mark" aria-hidden="true"
          ><FIcon name="Package" :size="18" aria-label=""
        /></span>
        <div>
          <h3>{{ t("distribution.libraryTitle") }}</h3>
          <p>{{ t("distribution.libraryHint") }}</p>
        </div>
      </div>
      <button
        type="button"
        class="control"
        :disabled="loading || busy"
        @click="refresh"
      >
        <FIcon name="RefreshCw" :size="13" aria-label="" />{{
          t("distribution.refreshLibrary")
        }}
      </button>
    </header>
    <div
      ref="dropArea"
      class="import-zone"
      :class="{ dragging }"
      :aria-busy="busy"
      @dragover.prevent="dragging = true"
      @dragleave="dragging = false"
      @drop.prevent="domDrop"
    >
      <span class="drop-mark" aria-hidden="true"
        ><FIcon name="Download" :size="22" aria-label=""
      /></span>
      <div class="import-copy">
        <h4>
          {{ t(dragging ? "distribution.dropNow" : "distribution.dropTitle") }}
        </h4>
        <p>
          {{
            t(
              checking
                ? "distribution.checkingArchives"
                : "distribution.dropHint",
            )
          }}
        </p>
      </div>
      <div class="import-actions">
        <button
          type="button"
          class="control"
          :disabled="busy"
          @click="pickFolder(t('distribution.chooseScmodFolder'))"
        >
          <FIcon name="FolderOpen" :size="14" aria-label="" />{{
            t("distribution.chooseScmodFolder")
          }}</button
        ><button
          type="button"
          class="control primary"
          :disabled="busy"
          @click="pickFiles"
        >
          <FIcon name="Plus" :size="14" aria-label="" />{{
            t("distribution.chooseScmodFiles")
          }}
        </button>
      </div>
    </div>
    <p class="target-line">
      <FIcon name="FolderOpen" :size="13" aria-label="" /><span>{{
        t("distribution.defaultInstallDirectory")
      }}</span
      ><code>{{
        library?.directory || t("distribution.configureDirectory")
      }}</code>
    </p>
    <p v-if="translatedError" class="notice error" role="alert">
      {{ translatedError }}
    </p>
    <p
      v-for="warning in library?.warnings ?? []"
      :key="warning"
      class="notice error"
      role="status"
    >
      {{ t("distribution.locationWarning", { detail: warning }) }}
    </p>
    <ul
      v-if="candidates.length"
      class="candidate-list"
      :aria-label="t('distribution.importQueue')"
    >
      <li v-for="candidate in candidates" :key="candidate.path">
        <FIcon
          :name="candidate.error ? 'AlertTriangle' : 'Package'"
          :size="17"
          aria-label=""
        />
        <div class="candidate-copy">
          <strong>{{
            nameOf(candidate.preview?.manifest, fileName(candidate.path))
          }}</strong
          ><small v-if="candidate.preview"
            >v{{ candidate.preview.manifest.version }} ·
            {{
              t("distribution.packageCount", {
                count: candidate.preview.packageCount,
              })
            }}
            · {{ formatCodeSize(candidate.preview.size) }}</small
          ><small v-else-if="candidate.error" class="error">{{
            t("distribution.checkFailed", { detail: runtimeDetail(candidate.error) })
          }}</small
          ><small v-else>{{ t("distribution.checkingArchives") }}</small
          ><code v-if="candidate.preview">{{
            candidate.preview.manifest.id
          }}</code
          ><code>{{ fileName(candidate.path) }}</code>
        </div>
        <button
          type="button"
          class="control"
          :disabled="
            !candidate.preview ||
            busy ||
            candidate.installed ||
            !library?.directory
          "
          @click="installOne(candidate)"
        >
          {{
            t(
              candidate.installed
                ? "distribution.importDone"
                : installing === candidate.path
                  ? "distribution.installing"
                  : "distribution.install",
            )
          }}
        </button>
      </li>
    </ul>
    <div class="installed-head">
      <h4>
        {{ t("distribution.installedTitle")
        }}<span>{{ library?.installed.length ?? 0 }}</span>
      </h4>
      <small>{{ t("distribution.inventoryHint") }}</small>
    </div>
    <p v-if="loading && !library" class="empty-state" role="status">
      {{ t("distribution.loadingLibrary") }}
    </p>
    <div v-else-if="!library?.installed.length" class="empty-state">
      <FIcon name="Package" :size="24" aria-label="" /><strong>{{
        t("distribution.noInstalled")
      }}</strong
      ><span>{{ t("distribution.noInstalledHint") }}</span>
    </div>
    <div v-else class="installed-layout">
      <ul class="installed-list">
        <li v-for="mod in library.installed" :key="keyOf(mod)">
          <button
            type="button"
            :class="{ selected: selectedKey === keyOf(mod) }"
            :aria-expanded="selectedKey === keyOf(mod)"
            :aria-controls="selectedKey === keyOf(mod) ? detailsId : undefined"
            @click="selectedKey = selectedKey === keyOf(mod) ? '' : keyOf(mod)"
          >
            <FIcon name="Package" :size="17" aria-label="" /><span
              ><strong>{{ nameOf(mod.manifest, mod.id) }}</strong
              ><small
                >{{
                  mod.manifest?.version
                    ? `v${mod.manifest.version}`
                    : t("distribution.unknownVersion")
                }}
                ·
                {{
                  t("distribution.packageCount", { count: mod.files.length })
                }}</small
              ><code>{{ mod.id }}</code></span
            ><small
              v-if="mod.files.some((file) => !file.present)"
              class="error"
              >{{ t("distribution.fileMissing") }}</small
            ><FIcon v-else name="ChevronRight" :size="14" aria-label="" />
          </button>
        </li>
      </ul>
      <InstalledScmodDetails v-if="selected" :id="detailsId" :mod="selected" />
      <p v-else class="detail-placeholder">
        {{ t("distribution.selectInstalled") }}
      </p>
    </div>
  </section>
</template>
<style scoped>
.scmod-card {
  background: linear-gradient(
    180deg,
    color-mix(in srgb, var(--surface-elevated) 70%, transparent),
    var(--surface)
  );
  border: 1px solid var(--border);
  border-radius: 14px;
  box-shadow:
    var(--shadow-sm),
    0 0 0 1px color-mix(in srgb, white 3%, transparent) inset;
  margin-top: 16px;
  padding: 18px;
  display: grid;
  gap: 14px;
  min-width: 0;
}
.card-head,
.card-brand,
.import-actions {
  display: flex;
  align-items: center;
  gap: 12px;
}
.card-head {
  justify-content: space-between;
  flex-wrap: wrap;
}
.card-brand {
  min-width: 0;
}
.card-mark {
  display: grid;
  place-items: center;
  width: 36px;
  height: 36px;
  flex-shrink: 0;
  border-radius: 10px;
  color: var(--primary);
  background: color-mix(in srgb, var(--primary) 12%, transparent);
  border: 1px solid color-mix(in srgb, var(--primary) 25%, transparent);
}
h3,
h4,
p {
  margin: 0;
}
h3 {
  font-size: 15px;
  font-weight: 650;
}
.card-brand p,
.import-copy p {
  margin-top: 5px;
  color: var(--muted-foreground);
  font-size: 12px;
  line-height: 1.5;
}
.control {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  min-height: 32px;
  padding: 6px 11px;
  border: 1px solid var(--border);
  border-radius: 7px;
  background: var(--surface-elevated);
  color: var(--foreground);
  font-size: 12px;
  cursor: pointer;
  white-space: nowrap;
}
.control:hover:not(:disabled) {
  background: var(--accent);
}
.control.primary {
  color: #fff;
  background: var(--primary);
  border-color: var(--primary);
}
.control:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}
.control:focus-visible,
.installed-list button:focus-visible {
  outline: 2px solid var(--primary);
  outline-offset: 2px;
}
.import-zone {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 14px;
  padding: 20px;
  border: 1px dashed color-mix(in srgb, var(--primary) 40%, var(--border));
  border-radius: 10px;
  background: color-mix(in srgb, var(--primary) 4%, transparent);
  transition:
    background-color 0.15s,
    border-color 0.15s;
}
.import-zone.dragging {
  border-color: var(--primary);
  background: color-mix(in srgb, var(--primary) 13%, transparent);
}
.drop-mark {
  color: var(--primary);
  display: inline-flex;
}
.import-copy {
  flex: 1;
  min-width: 180px;
}
.import-copy h4 {
  font-size: 14px;
  font-weight: 600;
}
.import-actions {
  flex-wrap: wrap;
  gap: 8px;
}
.target-line {
  display: flex;
  align-items: start;
  flex-wrap: wrap;
  gap: 7px;
  color: var(--muted-foreground);
  font-size: 11px;
}
.target-line code {
  overflow-wrap: anywhere;
  color: var(--foreground);
  font-size: 11px;
}
.notice {
  font-size: 12px;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  max-height: 150px;
  overflow: auto;
}
.error {
  color: var(--danger);
}
.candidate-list,
.installed-list {
  margin: 0;
  padding: 0;
  list-style: none;
  min-width: 0;
}
.candidate-list {
  display: grid;
  gap: 8px;
}
.candidate-list li {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 12px;
  border: 1px solid var(--border);
  border-radius: 8px;
  background: color-mix(in srgb, var(--background) 25%, transparent);
}
.candidate-copy {
  display: grid;
  gap: 4px;
  min-width: 0;
  flex: 1;
}
.candidate-copy strong,
.installed-list strong {
  font-size: 13px;
  font-weight: 600;
  overflow-wrap: anywhere;
}
.candidate-copy small,
.candidate-copy code {
  font-size: 11px;
  overflow-wrap: anywhere;
  color: var(--muted-foreground);
}
.candidate-copy .error {
  color: var(--danger);
}
.installed-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  flex-wrap: wrap;
  padding-top: 4px;
}
.installed-head h4 {
  font-size: 13px;
  font-weight: 600;
  display: flex;
  align-items: center;
  gap: 8px;
}
.installed-head h4 span {
  color: var(--muted-foreground);
  border: 1px solid var(--border);
  padding: 1px 6px;
  border-radius: 20px;
  font-size: 10px;
}
.installed-head > small {
  color: var(--muted-foreground);
  font-size: 11px;
}
.empty-state {
  display: grid;
  justify-items: center;
  gap: 10px;
  padding: 30px 16px;
  border: 1px solid var(--border);
  border-radius: 10px;
  color: var(--muted-foreground);
  font-size: 12px;
  text-align: center;
}
.empty-state strong {
  color: var(--foreground);
  font-weight: 500;
}
.installed-layout {
  display: grid;
  grid-template-columns: minmax(240px, 0.8fr) minmax(0, 1.2fr);
  border: 1px solid var(--border);
  border-radius: 10px;
  overflow: hidden;
  min-width: 0;
}
.installed-list {
  border-right: 1px solid var(--border);
  max-height: 430px;
  overflow: auto;
}
.installed-list li + li {
  border-top: 1px solid var(--border);
}
.installed-list button {
  width: 100%;
  display: flex;
  align-items: center;
  gap: 11px;
  padding: 15px;
  border: 0;
  text-align: left;
  background: transparent;
  color: var(--foreground);
  cursor: pointer;
}
.installed-list button:hover {
  background: var(--accent);
}
.installed-list button.selected {
  background: color-mix(in srgb, var(--primary) 10%, transparent);
  box-shadow: 3px 0 0 var(--primary) inset;
}
.installed-list button > span {
  flex: 1;
  min-width: 0;
  display: grid;
  gap: 4px;
}
.installed-list small,
.installed-list code {
  font-size: 11px;
  overflow-wrap: anywhere;
  color: var(--muted-foreground);
}
.installed-list small.error {
  color: var(--danger);
}
.detail-placeholder {
  padding: 30px;
  align-self: center;
  justify-self: center;
  color: var(--muted-foreground);
  font-size: 12px;
}
@media (max-width: 760px) {
  .installed-layout {
    grid-template-columns: 1fr;
  }
  .installed-list {
    border-right: 0;
    border-bottom: 1px solid var(--border);
    max-height: 260px;
  }
  .import-zone {
    padding: 15px;
  }
  .import-actions {
    width: 100%;
  }
  .import-actions .control {
    flex: 1;
  }
  .scmod-card {
    padding: 14px;
  }
}
@media (prefers-reduced-motion: reduce) {
  .import-zone {
    transition: none;
  }
}
</style>
