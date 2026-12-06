<script setup lang="ts">
import { onMounted, shallowRef } from "vue";
import FIcon from "@/components/extensions/FIcon.vue";
import FTypography from "@/components/extensions/FTypography.vue";
import SimCityDataSetup from "@/components/game-setup/SimCityDataSetup.vue";
import { directoryError, directoryErrorKey } from "@/lib/directoryError";
import { isTauri, tauriApi, type WorkspaceStatus } from "@/api";
import { useModProjectsStore } from "@/stores/modProjects";
const modStore = useModProjectsStore();
const workspace = shallowRef<WorkspaceStatus | null>(null);
const error = shallowRef("");
onMounted(async () => {
  if (!isTauri()) return;
  try { workspace.value = await tauriApi.workspace.get(); }
  catch (cause) { error.value = directoryErrorKey(cause); }
});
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
      <SimCityDataSetup @saved="modStore.loadSetupStatus()" />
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
    <p v-if="error" class="error-message" role="alert">{{ directoryError(error) }}</p>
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
