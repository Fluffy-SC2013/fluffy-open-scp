<script setup lang="ts">
import { inject, onBeforeUnmount, onMounted, shallowRef } from "vue";
import { useI18n } from "vue-i18n";
import { open } from "@tauri-apps/plugin-dialog";
import { invoke } from "@tauri-apps/api/core";
import { isTauri } from "@/api";
import { EDITOR_PACKAGES } from "@/composables/useEditorPackages";
import type { MapRecipe } from "./mapProject";
const recipe = defineModel<MapRecipe>({ required: true });
const props = defineProps<{ project?: string; disabled?: boolean }>();
const emit = defineEmits<{ chooseSource: [group: "sources" | "shared_sources", key: string] }>();
const { t } = useI18n();
const packages = inject(EDITOR_PACKAGES, null);
const busy = shallowRef(false);
const error = shallowRef(false);
const result = shallowRef<{ directory: string; sources: Record<string,string>; shared_sources: Record<string,string>; missing: string[]; ready: boolean }>();
let request = 0;
onBeforeUnmount(() => request++);
async function scan(directory?: string) {
  if (!props.project || !isTauri()) return;
  const token = ++request;
  const before = recipe.value;
  busy.value = true; error.value = false;
  try {
    const found = await invoke<NonNullable<typeof result.value>>("code_flow", {
      request: { project: props.project, action: "map-editor-discover-sources", payload: {
        ...(directory ? { directory } : {}), language: before.language,
        sources: before.sources, shared_sources: before.shared_sources,
      } },
    });
    if (token !== request || before !== recipe.value) return;
    result.value = found;
    if (found.ready) recipe.value = { ...before, sources: found.sources, shared_sources: found.shared_sources };
    if (directory && found.ready) await packages?.load(found.directory);
  } catch { if (token === request) error.value = true; }
  finally { if (token === request) busy.value = false; }
}
async function choose() {
  try {
    const folder = await open({ directory: true, multiple: false, title: t("mapEditor.sourceSetup.choose") });
    if (typeof folder === "string") await scan(folder);
  } catch { error.value = true; }
}
onMounted(() => { void scan(); });
</script>
<template>
  <section class="mapui-card mapui-span source-setup" :aria-busy="busy">
    <h3>{{ t('mapEditor.sourceSetup.title') }}</h3>
    <p>{{ t('mapEditor.sourceSetup.hint') }}</p>
    <p class="mapui-hint">{{ t('mapEditor.sourceSetup.example') }}</p>
    <div class="source-actions">
      <button type="button" class="mapui-button" :disabled="disabled || busy" @click="choose">{{ t('mapEditor.sourceSetup.choose') }}</button>
      <button type="button" class="mapui-button" :disabled="disabled || busy" @click="scan()">{{ t('mapEditor.sourceSetup.check') }}</button>
    </div>
    <p role="status">{{ t(busy ? 'mapEditor.sourceSetup.scanning' : error ? 'mapEditor.sourceSetup.failed' : result?.ready ? 'mapEditor.sourceSetup.ready' : 'mapEditor.sourceSetup.pending') }}</p>
    <p v-if="result?.directory" class="source-path">{{ result.directory }}</p>
    <ul v-if="result && !result.ready">
      <li v-for="key in result.missing" :key="key">{{ t(`mapEditor.sourceSetup.missing.${key}`) }}</li>
    </ul>
    <p class="mapui-hint">{{ t('mapEditor.sourceSetup.optional') }}</p>
    <details>
      <summary>{{ t('mapEditor.sourceSetup.advanced') }}</summary>
      <p class="mapui-hint">{{ t('mapEditor.sourceSetup.advancedHint') }}</p>
      <div v-for="group in ['sources','shared_sources'] as const" :key="group">
        <label v-for="(path,key) in recipe[group]" :key="key" class="mapui-field">
          {{ t(`mapEditor.sourceFiles.${key}`) }}
          <span class="mapui-field-row"><input :value="path" readonly :aria-label="t(`mapEditor.sourceFiles.${key}`)" />
            <button type="button" class="mapui-button" :disabled="disabled || busy" @click="emit('chooseSource',group,String(key))">{{ t('mapEditor.choose') }}</button>
          </span>
        </label>
      </div>
    </details>
  </section>
</template>
<style scoped>
.source-setup { display:grid; gap:var(--space-md); }
h3,p { margin:0; }
.source-actions { display:flex; flex-wrap:wrap; gap:var(--space-md); }
.source-path { overflow-wrap:anywhere; font-family:var(--font-mono); font-size:var(--text-caption); }
summary { cursor:pointer; }
details .mapui-field { margin-block:var(--space-md); }
</style>
