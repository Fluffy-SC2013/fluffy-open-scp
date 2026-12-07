<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { useI18n } from "vue-i18n";
import FIcon from "@/components/extensions/FIcon.vue";
import NumericCreateDialog from "./NumericCreateDialog.vue";
import NumericAssetEditor from "./NumericAssetEditor.vue";
import { modifiedCount, useNumericProject } from "./numericProject";
const props = defineProps<{ project: string }>();
const { t } = useI18n();
const { document, busy, ready, dirty, failure, invalid, validationError, load, save, add, refresh, patch, reset, remove } = useNumericProject(() => props.project);
const creating = ref(false);
const selected = ref<string | null>(null);
const search = ref("");
const active = computed(() => document.value.assets.find(asset => asset.id === selected.value));
const visible = computed(() => document.value.assets.filter(asset => `${asset.name} ${asset.input}`.toLowerCase().includes(search.value.trim().toLowerCase())));
const changes = computed(() => document.value.assets.reduce((sum, asset) => sum + modifiedCount(asset), 0));
async function create(tgi: string, name: string) {
  const id = await add(tgi, name);
  if (id) { creating.value = false; selected.value = id; }
}
onMounted(load);
defineExpose({ save });
</script>

<template>
  <section class="numeric-workbench" :aria-label="t('numericStudio.title')" :aria-busy="busy">
    <header class="numeric-toolbar"><h2>{{ t('numericStudio.title') }}</h2><span class="numeric-muted" role="status">{{ t(dirty ? 'numericStudio.unsaved' : 'numericStudio.saved') }}</span><div class="numeric-actions"><slot name="project-actions" /><button type="button" :disabled="!ready || busy || invalid || !dirty" @click="save">{{ t('numericStudio.save') }}</button><button type="button" class="primary" :disabled="!ready || busy || invalid" @click="creating = true">{{ t('numericStudio.add') }}</button></div></header>
    <div v-if="failure && !creating" class="numeric-failure" role="alert"><p>{{ t(failure.key) }}</p><details><summary>{{ t('numericStudio.errorDetails') }}</summary><pre>{{ failure.detail }}</pre></details><button v-if="!ready" type="button" :disabled="busy" @click="load">{{ t('numericStudio.retry') }}</button></div>
    <p v-if="busy && !ready" class="numeric-state" role="status">{{ t('numericStudio.loading') }}</p>
    <template v-else-if="ready">
      <p v-if="validationError" class="numeric-error" role="alert">{{ t(validationError) }}</p>
      <div class="numeric-content">
        <NumericAssetEditor v-if="active" :asset="active" :disabled="busy" @back="selected = null" @patch="(id, value) => patch(active!.id, id, value)" @reset="reset(active.id)" @refresh="refresh(active.id)" @remove="remove(active.id); selected = null" />
        <div v-else-if="!document.assets.length" class="numeric-empty"><div class="empty-card"><FIcon name="SlidersHorizontal" :size="28" aria-label="" /><h3>{{ t('numericStudio.emptyTitle') }}</h3><p>{{ t('numericStudio.emptyHint') }}</p><button type="button" class="primary" :disabled="busy" @click="creating = true">{{ t('numericStudio.add') }}</button></div></div>
        <template v-else>
          <div class="asset-list-head"><label class="numeric-search"><span>{{ t('numericStudio.search') }}</span><input v-model="search" type="search" /></label><span class="numeric-muted">{{ t('numericStudio.modified', { count: changes }) }}</span></div>
          <div class="numeric-grid"><button v-for="asset in visible" :key="asset.id" type="button" class="numeric-card" @click="selected = asset.id"><div><FIcon name="Box" :size="18" aria-label="" /><strong>{{ asset.name }}</strong></div><code>{{ asset.input }}</code><span>{{ asset.reason === 'resourceOnly' ? t('numericStudio.readOnlyResource') : !asset.core ? t('numericStudio.pending') : t('numericStudio.modified', { count: modifiedCount(asset) }) }}</span></button></div>
          <p v-if="!visible.length" class="numeric-state" role="status">{{ t('numericStudio.noResults') }}</p>
        </template>
      </div>
    </template>
    <NumericCreateDialog v-if="creating" :busy="busy" @close="creating = false" @create="create"><p v-if="failure" class="numeric-error" role="alert">{{ t(failure.key) }}</p></NumericCreateDialog>
  </section>
</template>

<style>
/* Hallmark · pre-emit critique: P4 H4 E4 S5 R5 V4 · tokens: design.md */
.numeric-workbench { min-inline-size: 0; min-block-size: 0; display: flex; flex-direction: column; flex: 1; font-size: var(--text-body); background: var(--surface); }
.numeric-workbench button, .numeric-dialog button { min-block-size: 28px; padding: 3px var(--space-md); border: 1px solid var(--border); border-radius: var(--radius-sm); background: var(--surface-elevated); color: var(--foreground); white-space: nowrap; cursor: pointer; }
.numeric-workbench button:hover:not(:disabled), .numeric-dialog button:hover:not(:disabled) { background: var(--surface-hover); }
.numeric-workbench button:active:not(:disabled), .numeric-dialog button:active:not(:disabled) { translate: 0 1px; }
.numeric-workbench button.primary, .numeric-dialog button.primary { background: var(--primary); color: var(--primary-foreground); }
.numeric-workbench button:disabled, .numeric-dialog button:disabled { opacity: .5; cursor: default; }
.numeric-workbench :is(button,input,summary):focus-visible, .numeric-dialog :is(button,input):focus-visible { outline: 2px solid var(--primary); outline-offset: 2px; }
.numeric-workbench input, .numeric-dialog input { min-inline-size: 0; inline-size: 100%; min-block-size: 28px; border: 1px solid var(--border); border-radius: var(--radius-sm); padding: 3px var(--space-sm); background: var(--surface-elevated); color: var(--foreground); }
.numeric-muted { color: var(--muted-foreground); font-size: var(--text-caption); }
.numeric-error { color: var(--danger); overflow-wrap: anywhere; }
.numeric-workbench .mono, .numeric-dialog .mono { font-family: var(--font-mono, monospace); }
.numeric-toolbar { display: flex; flex-wrap: wrap; align-items: center; gap: var(--space-md); padding: var(--space-md) var(--space-lg); border-block-end: 1px solid var(--border); }
.numeric-toolbar h2 { margin: 0; font-size: var(--text-body); font-weight: 600; }
.numeric-actions { display: flex; flex-wrap: wrap; align-items: center; gap: var(--space-sm); margin-inline-start: auto; }
.numeric-content { flex: 1; min-block-size: 0; overflow: auto; padding: var(--space-lg); }
.numeric-empty { min-block-size: 300px; block-size: 100%; display: grid; place-items: center; }
.empty-card { display: grid; justify-items: center; gap: var(--space-lg); max-inline-size: 420px; text-align: center; padding: var(--space-lg); border: 1px solid var(--border); border-radius: var(--radius-md); }
.empty-card h3, .empty-card p { margin: 0; overflow-wrap: anywhere; }
.empty-card h3 { font-size: var(--text-body); }
.empty-card p { color: var(--muted-foreground); }
.asset-list-head { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: var(--space-md); margin-block-end: var(--space-lg); }
.numeric-search { display: flex; flex-wrap: wrap; align-items: center; gap: var(--space-sm); }
.numeric-search input { flex: 1; inline-size: min(260px, 100%); }
.numeric-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(min(100%, 300px), 1fr)); gap: var(--space-lg); }
.numeric-workbench .numeric-card { display: grid; gap: var(--space-md); padding: var(--space-lg); text-align: start; min-inline-size: 0; white-space: normal; }
.numeric-card div { display: flex; align-items: center; gap: var(--space-md); min-inline-size: 0; }
.numeric-card strong { overflow-wrap: anywhere; font-weight: 500; }
.numeric-card code { font-family: var(--font-mono, monospace); overflow-wrap: anywhere; }
.numeric-card span { color: var(--muted-foreground); }
.numeric-state { text-align: center; padding: var(--space-lg); }
.numeric-failure { margin: var(--space-md); padding: var(--space-md); border: 1px solid var(--danger); }
.numeric-failure p { margin: 0; }
.numeric-failure pre { white-space: pre-wrap; overflow-wrap: anywhere; }
</style>
