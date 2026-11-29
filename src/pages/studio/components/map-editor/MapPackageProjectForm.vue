<script setup lang="ts">
import { computed, shallowRef } from "vue";
import { useI18n } from "vue-i18n";
import ProjectConfigTabs from "../asset/ProjectConfigTabs.vue";
import FSelect from "@/components/ui/FSelect.vue";
import FIcon from "@/components/extensions/FIcon.vue";
import MonacoEditor from "@/components/ui/MonacoEditor.vue";
import MapGenerationPanel from "./MapGenerationPanel.vue";
import MapResourceLayers from "./MapResourceLayers.vue";
import type { GenerationPreviews } from "./mapGeneration";
import MapProjectOverview from "./MapProjectOverview.vue";
import MapProjectFields from "./MapProjectFields.vue";
import {
  configTabs,
  type ConfigTab,
  type MapDraft,
  type MapRecipe,
} from "./mapProject";
const draft = defineModel<MapDraft>({ required: true });
const recipe = defineModel<MapRecipe>("recipe", { required: true });
const metadata = defineModel<{
  name: string;
  version: string;
  author: string;
  description: string;
}>("metadata", { required: true });
const props = defineProps<{
  manifest: Record<string, unknown>;
  generationPreview?: GenerationPreviews;
  previewBusy?: boolean;
  busy: boolean;
  dirty: boolean;
}>();
const emit = defineEmits<{
  close: [];
  save: [];
  importHeight: [];
  chooseSource: [group: "sources" | "shared_sources", key: string];
}>();
const { t } = useI18n();
const tab = shallowRef<ConfigTab>("overview");
const cityId = shallowRef(draft.value.cities[0]?.uid ?? "");
const city = computed({
  get: () => draft.value.cities.find((item) => item.uid === cityId.value),
  set: (value) => {
    if (value)
      draft.value = {
        ...draft.value,
        cities: draft.value.cities.map((item) =>
          item.uid === cityId.value ? value : item,
        ),
      };
  },
});
</script>
<template>
  <section class="map-config" :aria-label="t('mapEditor.configTitle')">
    <header>
      <strong
        ><FIcon name="FileJson" :size="15" aria-label="" />{{
          t("mapEditor.configTitle")
        }}<span v-if="dirty">{{ t("mapEditor.unsaved") }}</span></strong
      >
      <div>
        <button type="button" @click="emit('close')">
          ← {{ t("mapEditor.back") }}</button
        ><button
          type="button"
          class="primary"
          :disabled="busy"
          @click="emit('save')"
        >
          {{ t("mapEditor.save") }}
        </button>
      </div>
    </header>
    <div class="config-body">
      <ProjectConfigTabs
        v-model="tab"
        :tabs="configTabs"
        :label="t('mapEditor.configTitle')"
      />
      <div
        class="config-content"
        :class="{ 'config-content-json': tab === 'advanced' }"
        role="tabpanel"
        :aria-label="t(configTabs.find((item) => item.id === tab)!.labelKey)"
      >
        <template v-if="tab === 'overview'"
          ><p class="hint">{{ t("mapEditor.draftHint") }}</p>
          <MapProjectOverview
            :draft="draft"
            :recipe="recipe"
            :metadata="metadata"
            :manifest="props.manifest"
        /></template>
        <fieldset v-else-if="tab === 'basic'" :disabled="busy">
          <label
            v-for="key in ['name', 'version', 'author', 'description'] as const"
            :key="key"
            >{{ t(`mapEditor.${key}`)
            }}<input
              :value="metadata[key]"
              @input="
                metadata = {
                  ...metadata,
                  [key]: ($event.target as HTMLInputElement).value,
                }
              "
          /></label>
        </fieldset>
        <MonacoEditor
          v-else-if="tab === 'advanced'"
          :value="
            JSON.stringify(
              {
                ...manifest,
                ...metadata,
                map_editor: draft,
                map_recipe: recipe,
              },
              null,
              2,
            )
          "
          language="json"
          :editable="false"
          fill
        />
        <MapGenerationPanel
          v-else-if="tab === 'generation'"
          v-model="draft"
          :disabled="busy"
          :preview="generationPreview"
          :pending="previewBusy"
          @import-height="emit('importHeight')"
        />
        <MapResourceLayers
          v-else-if="tab === 'resources'"
          v-model="draft"
          :disabled="busy"
          :preview="generationPreview"
          :pending="previewBusy"
        />
        <template v-else
          ><FSelect
            v-if="tab === 'cities'"
            v-model="cityId"
            :aria-label="t('mapEditor.cities')"
            :options="
              draft.cities.map((item) => ({
                value: item.uid,
                label: t('mapEditor.newCity', { id: item.uid }),
              }))
            " /><MapProjectFields
            v-model="draft"
            v-model:recipe="recipe"
            v-model:city="city"
            :section="tab"
            :disabled="busy"
            @import-height="emit('importHeight')"
            @choose-source="(group, key) => emit('chooseSource', group, key)"
        /></template>
      </div>
    </div>
  </section>
</template>
<style scoped>
.map-config {
  height: 100%;
  min-height: 0;
  display: flex;
  flex-direction: column;
  background: var(--surface);
}
header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 10px 14px;
  gap: 10px;
  border-bottom: 1px solid var(--border);
}
header strong,
header > div {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 12px;
}
header strong span {
  font-size: 10px;
  color: var(--muted-foreground);
  font-weight: 400;
}
button {
  border: 1px solid var(--border);
  background: var(--surface-hover);
  color: var(--foreground);
  padding: 6px 10px;
  border-radius: var(--radius-sm);
  cursor: pointer;
}
.primary {
  background: var(--primary);
  color: var(--primary-foreground);
}
.config-body {
  display: flex;
  flex: 1;
  min-height: 0;
}
.config-content {
  flex: 1;
  min-width: 0;
  overflow: auto;
  padding: 16px;
}
.config-content-json {
  display: flex;
  flex-direction: column;
  min-height: 0;
  padding: 0;
  overflow: hidden;
}
.hint {
  font-size: 12px;
  color: var(--muted-foreground);
  line-height: 1.7;
  margin: 0 0 16px;
}
details {
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  padding: 12px;
  margin-bottom: 12px;
  font-size: 12px;
}
summary {
  font-weight: 600;
  cursor: pointer;
}
pre {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  font-size: 11px;
  line-height: 1.6;
  color: var(--muted-foreground);
}
fieldset {
  border: 0;
  padding: 0;
  display: grid;
  gap: 16px;
}
label {
  display: grid;
  gap: 6px;
  font-size: 12px;
  color: var(--muted-foreground);
}
input,
select {
  width: 100%;
  box-sizing: border-box;
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  padding: 6px 8px;
  color: var(--foreground);
}
button:focus-visible,
input:focus-visible,
select:focus-visible {
  outline: 2px solid var(--primary);
  outline-offset: 2px;
}
@media (max-width: 720px) {
  .config-body :deep(.project-tabs) {
    min-inline-size: 128px;
  }
  .config-content {
    padding: 10px;
  }
}
</style>
