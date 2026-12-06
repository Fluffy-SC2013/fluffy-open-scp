<script setup lang="ts">
import FSkeleton from "@/components/ui/FSkeleton.vue";
import type { GameFolder, PackageFile } from "@/api/tauri";
import GameFolderTreeNode from "./GameFolderTreeNode.vue";

interface Props {
  folders: GameFolder[];
  loading: boolean;
}
const props = defineProps<Props>();
const emit = defineEmits<{ open: [file: PackageFile] }>();
</script>

<template>
  <section class="folder-tree">
    <p class="panel-label">{{ $t("package.fileTree") }}</p>
    <div v-if="props.loading" class="tree-loading">
      <FSkeleton v-for="index in 6" :key="index" height="22px" rounded />
    </div>
    <div v-else-if="props.folders.length" class="tree-body" role="tree">
      <GameFolderTreeNode
        v-for="folder in props.folders"
        :key="folder.path"
        :folder="folder"
        :depth="0"
        :default-expanded="true"
        @open="emit('open', $event)"
      />
    </div>
    <div v-else class="tree-empty">
      <p>{{ $t("package.noFolders") }}</p>
      <small>{{ $t("package.chooseFolderHint") }}</small>
    </div>
  </section>
</template>

<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.folder-tree {
  background: var(--surface);
  display: flex;
  flex-direction: column;
  height: 100%;
  min-height: 0;
  overflow: auto;
  scrollbar-width: none;
}
.folder-tree::-webkit-scrollbar {
  display: none;
}
.panel-label {
  background: var(--surface);
  color: var(--subtle-foreground);
  flex: none;
  font-size: var(--text-micro);
  font-weight: 600;
  letter-spacing: 0.08em;
  margin: 0;
  padding: var(--space-md) var(--space-lg) var(--space-sm);
  position: sticky;
  text-transform: uppercase;
  top: 0;
  z-index: 1;
}
.tree-loading {
  display: grid;
  gap: var(--space-sm);
  padding: var(--space-md) var(--space-lg);
}
.tree-body {
  padding-bottom: var(--space-md);
}
.tree-empty {
  color: var(--subtle-foreground);
  display: grid;
  gap: var(--space-xs);
  padding: var(--space-2xl) var(--space-xl);
  text-align: center;
}
.tree-empty p {
  color: var(--muted-foreground);
  font-size: var(--text-caption);
  margin: 0;
}
.tree-empty small {
  font-size: var(--text-caption);
  line-height: 1.5;
}
</style>
