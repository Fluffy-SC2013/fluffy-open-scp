<script setup lang="ts">
import { computed, shallowRef, useId, useTemplateRef } from "vue";
import { useI18n } from "vue-i18n";
import FIcon from "@/components/extensions/FIcon.vue";
import { useToast } from "@/composables/useToast";
import { formatCodeSize } from "../code-support";
import InstalledScmodDetails from "./InstalledScmodDetails.vue";
import ScmodConvertPanel from "./ScmodConvertPanel.vue";
import {
  useScmodLibrary,
  fileName,
  requiresSaveDirectory,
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
  setSaveDirectory,
  pickSaveDirectory,
  install,
} = useScmodLibrary();
type ScmodTab = "install" | "convert";
/** Install native archives, or package legacy community files as SCMOD. */
const tab = shallowRef<ScmodTab>("install");
const panelId = useId();
const tabs = computed(() => [
  { id: "install" as const, label: t("distribution.tabInstall") },
  { id: "convert" as const, label: t("distribution.tabConvert") },
]);
const dropArea = useTemplateRef<HTMLElement>("dropArea");
const { dragging, domDrop } = useScmodDrop(dropArea, acceptPaths);
const selectedKey = shallowRef("");
const requiresSave = requiresSaveDirectory;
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
      : error.value === "save_destination_required"
        ? t("distribution.saveDirectoryRequired")
        : error.value
          ? t("distribution.libraryFailed", {
              detail: runtimeDetail(error.value),
            })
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
  const saves = requiresSaveDirectory(candidate);
  if (
    !window.confirm(
      t(
        saves ? "distribution.confirmImportSave" : "distribution.confirmImport",
        {
          name: nameOf(candidate.preview.manifest, fileName(candidate.path)),
          version: candidate.preview.manifest.version,
          id: candidate.preview.manifest.id,
          count: candidate.preview.packageCount,
          path: library.value.directory,
          save: candidate.saveDirectory?.trim() ?? "",
        },
      ),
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
    class="ui-card scmod-card"
    :aria-label="t('distribution.libraryTitle')"
  >
    <header class="ui-card-head">
      <div class="ui-card-title">
        <span class="ui-card-mark" aria-hidden="true"
          ><FIcon name="Package" :size="18" aria-label=""
        /></span>
        <div>
          <h3>{{ t("distribution.libraryTitle") }}</h3>
          <p>{{ t("distribution.libraryHint") }}</p>
        </div>
      </div>
      <button
        v-if="tab === 'install'"
        type="button"
        class="ui-btn sm"
        :disabled="loading || busy"
        @click="refresh"
      >
        <FIcon name="RefreshCw" :size="13" aria-label="" />{{
          t("distribution.refreshLibrary")
        }}
      </button>
    </header>

    <div
      class="ui-tabs"
      role="tablist"
      :aria-label="t('distribution.tabsLabel')"
    >
      <button
        v-for="item in tabs"
        :key="item.id"
        type="button"
        role="tab"
        class="ui-tab"
        :aria-selected="tab === item.id"
        :aria-controls="`${panelId}-${item.id}`"
        @click="tab = item.id"
      >
        {{ item.label }}
      </button>
    </div>

    <div
      v-if="tab === 'install'"
      :id="`${panelId}-install`"
      role="tabpanel"
      class="panel"
    >
      <div
        ref="dropArea"
        class="ui-dropzone import-zone"
        :class="{ dragging }"
        :aria-busy="busy"
        @dragover.prevent="dragging = true"
        @dragleave="dragging = false"
        @drop.prevent="domDrop"
      >
        <span class="ui-dropzone-mark" aria-hidden="true"
          ><FIcon name="Download" :size="22" aria-label=""
        /></span>
        <div class="ui-dropzone-copy">
          <h4>
            {{
              t(dragging ? "distribution.dropNow" : "distribution.dropTitle")
            }}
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
        <div class="ui-dropzone-actions">
          <button
            type="button"
            class="ui-btn"
            :disabled="busy"
            @click="pickFolder(t('distribution.chooseScmodFolder'))"
          >
            <FIcon name="FolderOpen" :size="14" aria-label="" />{{
              t("distribution.chooseScmodFolder")
            }}</button
          ><button
            type="button"
            class="ui-btn primary"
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
      <p v-if="translatedError" class="ui-notice ui-error" role="alert">
        {{ translatedError }}
      </p>
      <p
        v-for="warning in library?.warnings ?? []"
        :key="warning"
        class="ui-notice ui-error"
        role="status"
      >
        {{ t("distribution.locationWarning", { detail: warning }) }}
      </p>
      <ul
        v-if="candidates.length"
        class="ui-file-list candidate-list"
        :aria-label="t('distribution.importQueue')"
      >
        <li
          v-for="(candidate, index) in candidates"
          :key="candidate.path"
          class="ui-file"
        >
          <span class="ui-icon" :class="{ error: !!candidate.error }">
            <FIcon
              :name="candidate.error ? 'CircleAlert' : 'Package'"
              :size="17"
              aria-label=""
            />
          </span>
          <div class="ui-file-copy">
            <strong>{{
              nameOf(candidate.preview?.manifest, fileName(candidate.path))
            }}</strong
            ><small v-if="candidate.preview"
              >v{{ candidate.preview.manifest.version }} ·
              {{
                t(
                  requiresSave(candidate)
                    ? "distribution.saveCount"
                    : "distribution.packageCount",
                  {
                    count: requiresSave(candidate)
                      ? candidate.preview.manifest.files.filter(
                          (file) => file.target === "save-family",
                        ).length
                      : candidate.preview.packageCount,
                  },
                )
              }}
              · {{ formatCodeSize(candidate.preview.size) }}</small
            ><small v-else-if="candidate.error" class="ui-error">{{
              t("distribution.checkFailed", {
                detail: runtimeDetail(candidate.error),
              })
            }}</small
            ><small v-else>{{ t("distribution.checkingArchives") }}</small
            ><code v-if="candidate.preview">{{
              candidate.preview.manifest.id
            }}</code
            ><code>{{ fileName(candidate.path) }}</code>
          </div>
          <div v-if="requiresSave(candidate)" class="candidate-save">
            <label class="ui-label" :for="`${detailsId}-save-${index}`">{{
              t("distribution.saveDirectoryLabel")
            }}</label>
            <div class="ui-input-group">
              <input
                :id="`${detailsId}-save-${index}`"
                class="ui-input"
                type="text"
                spellcheck="false"
                :placeholder="t('distribution.saveDirectoryPlaceholder')"
                :value="candidate.saveDirectory ?? ''"
                :disabled="busy"
                @input="
                  setSaveDirectory(
                    candidate.path,
                    ($event.target as HTMLInputElement).value,
                  )
                "
              />
              <button
                type="button"
                class="ui-btn"
                :disabled="busy"
                @click="
                  pickSaveDirectory(
                    candidate.path,
                    t('distribution.chooseSaveDirectory'),
                  )
                "
              >
                <FIcon name="FolderOpen" :size="14" aria-label="" />{{
                  t("distribution.chooseSaveDirectory")
                }}
              </button>
            </div>
            <p class="ui-hint">{{ t("distribution.saveDirectoryHint") }}</p>
          </div>
          <button
            type="button"
            class="ui-btn sm install-button"
            :disabled="
              !candidate.preview ||
              busy ||
              candidate.installed ||
              !library?.directory ||
              (requiresSave(candidate) && !candidate.saveDirectory?.trim())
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
          }}<span class="ui-count">{{ library?.installed.length ?? 0 }}</span>
        </h4>
        <small>{{ t("distribution.inventoryHint") }}</small>
      </div>
      <p v-if="loading && !library" class="ui-empty" role="status">
        {{ t("distribution.loadingLibrary") }}
      </p>
      <div v-else-if="!library?.installed.length" class="ui-empty">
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
              :aria-controls="
                selectedKey === keyOf(mod) ? detailsId : undefined
              "
              @click="
                selectedKey = selectedKey === keyOf(mod) ? '' : keyOf(mod)
              "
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
        <InstalledScmodDetails
          v-if="selected"
          :id="detailsId"
          :mod="selected"
        />
        <p v-else class="detail-placeholder">
          {{ t("distribution.selectInstalled") }}
        </p>
      </div>
    </div>

    <ScmodConvertPanel v-else :id="`${panelId}-convert`" role="tabpanel" />
  </section>
</template>
<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.panel {
  display: grid;
  gap: var(--space-lg);
  min-width: 0;
  padding: var(--space-xl);
}
h4,
p {
  margin: 0;
}
.target-line {
  align-items: start;
  color: var(--muted-foreground);
  display: flex;
  flex-wrap: wrap;
  font-size: var(--text-caption);
  gap: 7px;
}
.target-line code {
  color: var(--foreground);
  font-size: var(--text-caption);
  overflow-wrap: anywhere;
}
.candidate-save {
  display: grid;
  flex-basis: 100%;
  gap: var(--space-sm);
}
.installed-head {
  align-items: center;
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-md);
  justify-content: space-between;
  padding-top: var(--space-xs);
}
.installed-head h4 {
  align-items: center;
  display: flex;
  font-size: var(--text-body);
  font-weight: 600;
  gap: var(--space-md);
}
.installed-head > small {
  color: var(--muted-foreground);
  font-size: var(--text-caption);
}
.installed-layout {
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  display: grid;
  grid-template-columns: minmax(240px, 0.8fr) minmax(0, 1.2fr);
  min-width: 0;
  overflow: hidden;
}
.installed-list {
  border-right: 1px solid var(--border);
  list-style: none;
  margin: 0;
  max-height: 430px;
  overflow: auto;
  padding: 0;
}
.installed-list li + li {
  border-top: 1px solid var(--border);
}
.installed-list button {
  align-items: center;
  background: transparent;
  border: 0;
  color: var(--foreground);
  cursor: pointer;
  display: flex;
  font: inherit;
  gap: 11px;
  padding: 15px;
  text-align: left;
  width: 100%;
}
.installed-list button:hover {
  background: var(--accent);
}
.installed-list button.selected {
  background: color-mix(in srgb, var(--primary) 10%, transparent);
  box-shadow: 3px 0 0 var(--primary) inset;
}
.installed-list button > span {
  display: grid;
  flex: 1;
  gap: var(--space-xs);
  min-width: 0;
}
.installed-list strong {
  font-size: var(--text-body);
  font-weight: 600;
  overflow-wrap: anywhere;
}
.installed-list small,
.installed-list code {
  color: var(--muted-foreground);
  font-size: var(--text-caption);
  overflow-wrap: anywhere;
}
.installed-list small.error {
  color: var(--danger);
}
.detail-placeholder {
  align-self: center;
  color: var(--muted-foreground);
  font-size: var(--text-caption);
  justify-self: center;
  padding: 30px;
}
@media (max-width: 760px) {
  .panel {
    padding: var(--space-lg);
  }
  .installed-layout {
    grid-template-columns: 1fr;
  }
  .installed-list {
    border-bottom: 1px solid var(--border);
    border-right: 0;
    max-height: 260px;
  }
}
</style>
