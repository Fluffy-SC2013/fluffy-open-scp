<script setup lang="ts">
import { onBeforeUnmount, onMounted, shallowRef } from "vue";
import { isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useI18n } from "vue-i18n";
import { useToast } from "@/composables/useToast";
const desktop = isTauri();
const appWindow = desktop ? getCurrentWindow() : null;
const maximized = shallowRef(false);
const busy = shallowRef(false);
const { t } = useI18n();
const toast = useToast();
let disposed = false;
let unlisten: (() => void) | undefined;
async function syncMaximized() {
  if (!appWindow) return;
  const value = await appWindow.isMaximized();
  if (!disposed) maximized.value = value;
}
onMounted(async () => {
  if (!appWindow) return;
  try {
    const stop = await appWindow.onResized(() => {
      void syncMaximized().catch(() => {});
    });
    if (disposed) {
      stop();
      return;
    }
    unlisten = stop;
    await syncMaximized();
  } catch {
    toast.error(t("shell.windowActionFailed"));
  }
});
onBeforeUnmount(() => {
  disposed = true;
  unlisten?.();
});
async function action(kind: "minimize" | "toggleMaximize" | "close") {
  if (!appWindow || busy.value) return;
  busy.value = true;
  try {
    await appWindow[kind]();
    if (kind === "toggleMaximize") await syncMaximized();
  } catch {
    toast.error(t("shell.windowActionFailed"));
  } finally {
    busy.value = false;
  }
}
</script>
<template>
  <div
    v-if="desktop"
    class="window-controls"
    role="group"
    :aria-label="t('shell.windowControls')"
  >
    <button
      type="button"
      :disabled="busy"
      :aria-label="t('shell.minimizeWindow')"
      :title="t('shell.minimizeWindow')"
      @click="action('minimize')"
    >
      <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M3 8h10" /></svg>
    </button>
    <button
      type="button"
      :disabled="busy"
      :aria-label="
        t(maximized ? 'shell.restoreWindow' : 'shell.maximizeWindow')
      "
      :title="t(maximized ? 'shell.restoreWindow' : 'shell.maximizeWindow')"
      @click="action('toggleMaximize')"
    >
      <svg v-if="maximized" viewBox="0 0 16 16" aria-hidden="true">
        <path d="M5 5V3h8v8h-2M3 5h8v8H3Z" />
      </svg>
      <svg v-else viewBox="0 0 16 16" aria-hidden="true">
        <path d="M3 3h10v10H3Z" />
      </svg>
    </button>
    <button
      type="button"
      class="window-close"
      :disabled="busy"
      :aria-label="t('shell.closeWindow')"
      :title="t('shell.closeWindow')"
      @click="action('close')"
    >
      <svg viewBox="0 0 16 16" aria-hidden="true">
        <path d="m3 3 10 10M3 13 13 3" />
      </svg>
    </button>
  </div>
</template>
<style scoped>
.window-controls {
  display: flex;
  flex-shrink: 0;
  align-items: stretch;
}
.window-controls button {
  display: grid;
  place-items: center;
  width: 46px;
  min-height: var(--control-height);
  padding: 0;
  border: 0;
  border-radius: 0;
  background: transparent;
  color: var(--muted-foreground);
  cursor: default;
}
.window-controls button:hover {
  background: var(--surface-hover);
  color: var(--foreground);
}
.window-controls .window-close:hover {
  background: #c42b1c;
  color: #fff;
}
.window-controls button:focus-visible {
  outline: 2px solid var(--primary);
  outline-offset: -3px;
}
.window-controls svg {
  width: 12px;
  height: 12px;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.2;
}
</style>
