<script setup lang="ts">
import { appConfig } from "@/config/app";
import WindowControls from "./WindowControls.vue";
</script>
<template>
  <header class="window-titlebar" data-tauri-drag-region>
    <span data-tauri-drag-region>{{ appConfig.name }}</span>
    <WindowControls />
  </header>
</template>
<style scoped>
.window-titlebar {
  display: flex;
  align-items: stretch;
  justify-content: space-between;
  height: 32px;
  background: var(--surface);
  border-bottom: 1px solid var(--border);
  color: var(--muted-foreground);
  user-select: none;
  position: sticky;
  top: 0;
  z-index: 20;
}
.window-titlebar span {
  font-size: var(--text-caption);
  padding-inline: var(--space-lg);
  display: flex;
  align-items: center;
  flex: 1;
}
</style>
