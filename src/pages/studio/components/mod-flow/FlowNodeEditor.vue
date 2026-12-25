<script setup lang="ts">
import FSheet from "@/components/ui/FSheet.vue";
import RasterFlowTool from './RasterFlowTool.vue';
import NodeConfigForm from "./NodeConfigForm.vue";
import { useI18n } from "vue-i18n";
import type { FlowSchema } from "./contracts";
defineProps<{
  schema: FlowSchema | null;
  busy: boolean;
  project: string;
  schemas: FlowSchema[];
}>();
const emit = defineEmits<{ save: [schema: FlowSchema] }>();
const open = defineModel<boolean>("open", { default: false });
const { t } = useI18n();
</script>
<template>
  <FSheet v-model:open="open" :label="t('flow.edit')" width="min(520px,94vw)"
    ><header class="editor-heading">
      <h2>{{ schema ? t(`flow.nodes.${schema.kind}`) : t("flow.edit") }}</h2>
      <button @click="open = false">{{ t("flow.close") }}</button>
    </header>
    <RasterFlowTool v-if="schema && schema.kind === 'texture-input'" :schema="schema" :project="project" :busy="busy" @save="emit('save', $event)" />
    <NodeConfigForm
      v-else
      :schema="schema"
      :busy="busy"
      @save="emit('save', $event)"
  /></FSheet>
</template>
<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.editor-heading {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: var(--space-xl);
}
.editor-heading h2 {
  font-size: var(--text-section);
  margin: 0;
}
.editor-heading button {
  height: 26px;
  padding: 0 var(--space-md);
  font-size: var(--text-caption);
  border: 1px solid var(--border);
  border-radius: 5px;
  background: var(--surface);
  color: inherit;
}
</style>
