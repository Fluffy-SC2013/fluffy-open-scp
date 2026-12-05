<script setup lang="ts">
import { computed, onMounted, shallowRef } from "vue";
import { useI18n } from "vue-i18n";
import FIcon from "@/components/extensions/FIcon.vue";
import FTypography from "@/components/extensions/FTypography.vue";
import {
  isTauri,
  tauriApi,
  type GameDirectoryDetection,
  type SettingsStatus,
  type WorkspaceStatus,
} from "@/api";
import { useModProjectsStore } from "@/stores/modProjects";

const modStore = useModProjectsStore();
const { t } = useI18n();

type AddressKey = "game";
const addressBusy = shallowRef<AddressKey | null>(null);
const addressError = shallowRef("");
const addressSaved = shallowRef(false);

// 地址管理（2026-10-29 目录治理）：文档工作区与模组根已自动落在安装
// 目录下（internal_dirs），不再支持手动指定，仅保留游戏数据目录。
const addresses = computed(() => {
  const status = modStore.setupStatus;
  return [
    {
      key: "game" as AddressKey,
      label: t("settings.addressGame"),
      hint: t("settings.addressGameHint"),
      path: status?.game.path ?? "",
      ok: Boolean(status?.game.path && status?.game.isDirectory),
    },
  ];
});

async function pickAddress(key: AddressKey) {
  addressBusy.value = key;
  addressError.value = "";
  addressSaved.value = false;
  try {
    const path = await tauriApi.workspace.pickDirectory(
      t("settings.addressPickTitle"),
    );
    if (!path) return;
    await tauriApi.settings.setGameDirectory(path);
    await modStore.loadSetupStatus();
    await load();
    addressSaved.value = true;
  } catch (cause) {
    addressError.value = messageOf(cause);
  } finally {
    addressBusy.value = null;
  }
}

const gamePath = shallowRef("");
const status = shallowRef<SettingsStatus | null>(null);
const workspace = shallowRef<WorkspaceStatus | null>(null);
const detection = shallowRef<GameDirectoryDetection | null>(null);
const loading = shallowRef(false);
const saved = shallowRef(false);
const error = shallowRef("");

onMounted(() => {
  if (isTauri()) {
    load();
    void modStore.loadSetupStatus();
  }
});
async function load() {
  loading.value = true;
  error.value = "";
  try {
    [status.value, workspace.value, detection.value] = await Promise.all([
      tauriApi.settings.get(),
      tauriApi.workspace.get(),
      tauriApi.settings.detectGameDirectory(),
    ]);
    gamePath.value = status.value.gameDataPath ?? "";
  } catch (cause) {
    error.value = messageOf(cause);
  } finally {
    loading.value = false;
  }
}
async function saveGameDirectory() {
  if (!gamePath.value.trim()) return;
  loading.value = true;
  error.value = "";
  saved.value = false;
  try {
    status.value = await tauriApi.settings.setGameDirectory(
      gamePath.value.trim(),
    );
    saved.value = true;
    detection.value = await tauriApi.settings.detectGameDirectory();
  } catch (cause) {
    error.value = messageOf(cause);
  } finally {
    loading.value = false;
  }
}
function messageOf(cause: unknown) {
  if (cause && typeof cause === "object" && "message" in cause)
    return String(cause.message);
  return cause instanceof Error ? cause.message : String(cause);
}
</script>

<template>
  <section class="settings-page">
    <header class="page-heading">
      <div>
        <FTypography :header="1" spacing="none">{{
          $t("settings.title")
        }}</FTypography
        ><FTypography paragraphy type="secondary">{{
          $t("settings.description")
        }}</FTypography>
      </div>
    </header>
    <p v-if="!isTauri()" class="runtime-note" role="status">
      <FIcon name="Info" :size="16" aria-label="" />{{
        $t("runtime.browserNotice")
      }}
    </p>
    <article class="settings-card">
      <div class="section-heading">
        <FIcon name="MapPin" :size="18" aria-label="" />
        <div>
          <FTypography :header="3" spacing="none">{{
            $t("settings.addressTitle")
          }}</FTypography
          ><FTypography paragraphy type="secondary">{{
            $t("settings.addressDescription")
          }}</FTypography>
        </div>
      </div>
      <ul class="address-list">
        <li v-for="entry in addresses" :key="entry.key" class="address-row">
          <span
            class="status-dot"
            :class="{ ok: entry.ok }"
            aria-hidden="true"
          ></span>
          <div class="address-text">
            <strong>{{ entry.label }}</strong>
            <code :class="{ missing: !entry.ok }">{{
              entry.path || $t("settings.addressUnset")
            }}</code>
            <small>{{ entry.hint }}</small>
          </div>
          <button
            class="secondary-button"
            type="button"
            :disabled="addressBusy !== null"
            @click="pickAddress(entry.key)"
          >
            <FIcon
              :name="addressBusy === entry.key ? 'Loader2' : 'FolderOpen'"
              :size="15"
              aria-label=""
            />{{ $t("settings.addressPick") }}
          </button>
        </li>
      </ul>
      <p v-if="addressSaved" class="success-message" role="status">
        {{ $t("settings.saved") }}
      </p>
      <p v-if="addressError" class="error-message" role="alert">
        {{ addressError }}
      </p>
    </article>
    <article class="settings-card">
      <div class="section-heading">
        <FIcon name="FolderOpen" :size="18" aria-label="" />
        <div>
          <FTypography :header="3" spacing="none">{{
            $t("settings.gameDirectoryTitle")
          }}</FTypography
          ><FTypography paragraphy type="secondary">{{
            $t("settings.gameDirectoryDescription")
          }}</FTypography>
        </div>
      </div>
      <form class="settings-form" @submit.prevent="saveGameDirectory">
        <label for="game-directory">{{
          $t("settings.gameDirectoryLabel")
        }}</label>
        <div class="form-row">
          <input
            id="game-directory"
            v-model="gamePath"
            autocomplete="off"
            :placeholder="$t('settings.gameDirectoryPlaceholder')"
          /><button class="primary-button" type="submit" :disabled="loading">
            <FIcon name="Save" :size="16" aria-label="" />{{
              loading ? $t("common.loading") : $t("settings.save")
            }}
          </button>
        </div>
        <p v-if="saved" class="success-message" role="status">
          {{ $t("settings.saved") }}
        </p>
        <p
          v-if="status?.gameDirectory && !status.gameDirectory.accessible"
          class="warning-message"
          role="alert"
        >
          {{ $t("settings.gameDirectoryUnavailable") }}
        </p>
      </form>
      <div v-if="detection" class="candidate-list">
        <FTypography :header="4" spacing="none">{{
          $t("settings.detectedCandidates")
        }}</FTypography>
        <div
          v-for="candidate in detection.candidates"
          :key="candidate.path"
          class="candidate"
        >
          <FIcon
            :name="candidate.hasPackageMarker ? 'CircleCheck' : 'CircleAlert'"
            :color="
              candidate.hasPackageMarker
                ? 'var(--success)'
                : 'var(--muted-foreground)'
            "
            :size="16"
            aria-label=""
          /><span>{{ candidate.path }}</span
          ><small>{{
            candidate.hasPackageMarker
              ? $t("settings.packageMarkerFound")
              : $t("settings.noPackageMarker")
          }}</small>
        </div>
      </div>
    </article>
    <article class="settings-card">
      <div class="section-heading">
        <FIcon name="BookOpen" :size="18" aria-label="" />
        <div>
          <FTypography :header="3" spacing="none">{{
            $t("settings.workspaceTitle")
          }}</FTypography
          ><FTypography paragraphy type="secondary">{{
            $t("settings.workspaceDescription")
          }}</FTypography>
        </div>
      </div>
      <div class="workspace-status">
        <span>{{
          workspace?.rootPath ?? $t("settings.workspaceNotConfigured")
        }}</span
        ><RouterLink class="secondary-button" to="/workspace"
          ><FIcon name="FolderOpen" :size="16" aria-label="" />{{
            $t("settings.openWorkspace")
          }}</RouterLink
        >
      </div>
    </article>
    <p v-if="error" class="error-message" role="alert">{{ error }}</p>
  </section>
</template>

<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.settings-page {
  display: grid;
  gap: var(--space-lg);
  max-width: 820px;
}
.page-heading {
  align-items: flex-start;
  display: flex;
  justify-content: space-between;
}
.eyebrow {
  color: var(--primary);
  font-size: var(--text-caption);
  font-weight: 600;
  letter-spacing: 0.08em;
  margin: 0 0 10px;
  text-transform: uppercase;
}
.runtime-note,
.settings-card {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-lg);
  box-shadow: var(--shadow-sm);
}
.runtime-note {
  align-items: center;
  color: var(--muted-foreground);
  display: flex;
  font-size: var(--text-caption);
  gap: var(--space-md);
  padding: var(--space-lg) var(--space-lg);
}
.settings-card {
  display: grid;
  gap: var(--space-xl);
  padding: var(--space-lg);
}
.section-heading {
  align-items: flex-start;
  display: flex;
  gap: var(--space-lg);
}
.section-heading > svg {
  color: var(--primary);
  flex: none;
  margin-top: 3px;
}
.settings-form {
  border-top: 1px solid var(--border);
  padding-top: var(--space-xl);
}
.settings-form label {
  color: var(--muted-foreground);
  display: block;
  font-size: var(--text-caption);
  margin-bottom: 7px;
}
.form-row {
  display: flex;
  gap: var(--space-md);
}
.form-row input {
  background: var(--surface-elevated);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  color: var(--foreground);
  font: inherit;
  min-width: 0;
  padding: var(--space-md) 11px;
  width: 100%;
}
.form-row input:focus-visible {
  outline: 2px solid var(--ring);
  outline-offset: 2px;
}
.primary-button,
.secondary-button {
  align-items: center;
  border-radius: var(--radius-sm);
  cursor: pointer;
  display: inline-flex;
  font-size: var(--text-caption);
  font-weight: 600;
  gap: 7px;
  justify-content: center;
  min-height: var(--control-height);
  padding: 0 var(--space-lg);
  text-decoration: none;
  white-space: nowrap;
}
.primary-button {
  background: var(--primary);
  border: 1px solid var(--primary);
  color: var(--primary-foreground);
}
.secondary-button {
  background: var(--surface-hover);
  border: 1px solid var(--border);
  color: var(--foreground);
}
.primary-button:disabled {
  cursor: wait;
  opacity: 0.6;
}
.success-message {
  color: var(--success);
  font-size: var(--text-caption);
  margin: 9px 0 0;
}
.warning-message,
.error-message {
  color: var(--danger);
  font-size: var(--text-caption);
  margin: 9px 0 0;
}
.candidate-list {
  display: grid;
  gap: var(--space-md);
}
.candidate {
  align-items: center;
  background: var(--surface-elevated);
  border-radius: var(--radius-sm);
  display: grid;
  gap: var(--space-md);
  grid-template-columns: auto 1fr auto;
  padding: var(--space-md) var(--space-lg);
}
.candidate span {
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
  font-size: var(--text-caption);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.candidate small {
  color: var(--muted-foreground);
  font-size: var(--text-caption);
}
.workspace-status {
  align-items: center;
  background: var(--surface-elevated);
  border-radius: var(--radius-sm);
  display: flex;
  font-size: var(--text-caption);
  gap: var(--space-lg);
  justify-content: space-between;
  padding: var(--space-lg);
}
.workspace-status > span {
  color: var(--muted-foreground);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
@media (max-width: 600px) {
  .form-row,
  .workspace-status {
    align-items: stretch;
    flex-direction: column;
  }
  .candidate {
    grid-template-columns: auto 1fr;
  }
  .candidate small {
    grid-column: 2;
  }
  .form-row button {
    width: 100%;
  }
}
.address-list {
  display: grid;
  gap: var(--space-md);
  list-style: none;
  margin: 0;
  padding: 0;
}
.address-row {
  align-items: center;
  background: var(--surface-elevated);
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  display: grid;
  gap: var(--space-lg);
  grid-template-columns: 14px minmax(0, 1fr) auto;
  padding: var(--space-md) var(--space-lg);
}
.status-dot {
  border-radius: 50%;
  background: var(--muted-foreground);
  height: 9px;
  width: 9px;
}
.status-dot.ok {
  background: var(--success);
  box-shadow: 0 0 0 3px color-mix(in srgb, var(--success) 16%, transparent);
}
.address-text {
  display: grid;
  gap: var(--space-2xs);
  min-width: 0;
}
.address-text strong {
  font-size: var(--text-caption);
}
.address-text code {
  color: var(--muted-foreground);
  font-size: var(--text-caption);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.address-text code.missing {
  color: var(--warning);
}
.address-text small {
  color: var(--subtle-foreground);
  font-size: var(--text-caption);
}
</style>
