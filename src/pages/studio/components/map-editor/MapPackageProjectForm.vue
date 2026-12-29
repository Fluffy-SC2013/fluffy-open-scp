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
import MapImagesPanel from "./MapImagesPanel.vue";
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
  initialTab?: ConfigTab;
  project?: string;
  manifest: Record<string, unknown>;
  generationPreview?: GenerationPreviews;
  previewBusy?: boolean;
  busy: boolean;
}>();
const emit = defineEmits<{
  close: [];
  importHeight: [];
  chooseSource: [group: "sources" | "shared_sources", key: string];
}>();
const { t, locale } = useI18n();
const tab = shallowRef<ConfigTab>(props.initialTab ?? "generation");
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
const cityOptions = computed(() =>
  draft.value.cities.map((item) => ({
    value: item.uid,
    label:
      (locale.value.startsWith("zh") ? item.nameZh : item.nameEn) ||
      t("mapEditor.newCity", { id: item.uid }),
  })),
);
const basicFields = ["name", "version", "author", "description"] as const;
function basicValue(key: (typeof basicFields)[number]) {
  return metadata.value[key];
}
function setBasic(key: (typeof basicFields)[number], event: Event) {
  metadata.value = {
    ...metadata.value,
    [key]: (event.target as HTMLInputElement).value,
  };
}
</script>
<template>
  <section class="map-config" :aria-label="t('mapEditor.configTitle')">
    <header class="map-config-head">
      <div class="map-config-title">
        <FIcon name="FileJson" :size="15" aria-label="" />
        <strong>{{ t("mapEditor.configTitle") }}</strong>
      </div>
      <button type="button" class="mapui-button" @click="emit('close')">
        ← {{ t("mapEditor.back") }}
      </button>
    </header>
    <div class="config-body">
      <ProjectConfigTabs
        v-model="tab"
        :tabs="configTabs"
        :label="t('mapEditor.configTitle')"
      />
      <div
        class="config-content mapui-panel"
        :class="{ 'config-content-json': tab === 'advanced' }"
        role="tabpanel"
        :aria-label="t(configTabs.find((item) => item.id === tab)!.labelKey)"
      >
        <div v-if="tab !== 'advanced'" class="config-context">
          <strong>{{
            t(configTabs.find((item) => item.id === tab)!.labelKey)
          }}</strong>
          <span
            >{{ draft.sideMeters / 1000 }} km · {{ t("mapEditor.seaLevel") }}
            {{ draft.seaLevel }} · {{ t("mapEditor.cities") }}
            {{ draft.cities.length }}</span
          >
        </div>
        <template v-if="tab === 'overview'"
          ><MapProjectOverview
            :draft="draft"
            :recipe="recipe"
            :metadata="metadata"
            :manifest="manifest"
          />
          <p class="mapui-hint">{{ t("mapEditor.draftHint") }}</p></template
        >
        <template v-else-if="tab === 'basic'"
          ><fieldset class="mapui-form" :disabled="busy">
            <label
              v-for="key in basicFields"
              :key="key"
              class="mapui-field"
              :class="{
                'mapui-start': key === 'author',
                'mapui-from-second': key === 'description',
              }"
              >{{ t(`mapEditor.${key}`)
              }} {{ t(key === "description" ? "studioSetup.creation.optional" : "studioSetup.creation.required") }}
              <input :aria-required="key !== 'description'" :aria-invalid="key !== 'description' && !basicValue(key).trim()" :value="basicValue(key)" @input="setBasic(key, $event)"
            /></label>
            <div class="mapui-span">
              <MapProjectFields
                v-model="draft"
                section="biome"
                :disabled="busy"
              />
            </div>
          </fieldset>
          <p class="mapui-hint">
            {{ t("mapEditor.basicHint", { path: "package.json" }) }}
          </p>
        </template>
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
        <template v-else
          ><MapGenerationPanel
            v-if="tab === 'generation'"
            v-model="draft"
            :disabled="busy"
            :preview="generationPreview"
            :pending="previewBusy"
            @import-height="emit('importHeight')" />
          <MapResourceLayers
            v-else-if="tab === 'resources'"
            v-model="draft"
            :disabled="busy"
            :preview="generationPreview"
            :pending="previewBusy" />
          <MapImagesPanel
            v-else-if="tab === 'images'"
            v-model="recipe"
            :project="project"
            :busy="busy" />
          <template v-else>
            <div v-if="tab === 'cities'" class="mapui-form">
              <label class="mapui-field"
                >{{ t("mapEditor.cities")
                }}<FSelect
                  v-model="cityId"
                  :aria-label="t('mapEditor.cities')"
                  :options="cityOptions"
              /></label>
            </div>
            <MapProjectFields
              v-model="draft"
              v-model:recipe="recipe"
              v-model:city="city"
              :section="tab"
              :project="project"
              :disabled="busy"
              @choose-source="(group, key) => emit('chooseSource', group, key)"
            /> </template
        ></template>
      </div>
    </div>
  </section>
</template>
<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.map-config {
  height: 100%;
  min-height: 0;
  display: flex;
  flex-direction: column;
  background: var(--surface);
  color: var(--foreground);
}
.map-config-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-md);
  padding: var(--space-md) var(--space-lg);
  border-bottom: 1px solid var(--border);
  font-size: var(--text-caption);
}
.map-config-title {
  display: flex;
  align-items: center;
  gap: var(--space-md);
  min-width: 0;
  font-size: var(--text-body);
}
.map-config-title strong {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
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
  padding: var(--space-lg) var(--space-xl);
}
.config-context {
  display: flex;
  align-items: baseline;
  flex-wrap: wrap;
  gap: var(--space-md);
  border-bottom: 1px solid var(--border);
  padding-bottom: var(--space-md);
}
.config-context strong {
  font-size: var(--text-body);
}
.config-context span {
  font-size: var(--text-caption);
  color: var(--muted-foreground);
  font-variant-numeric: tabular-nums;
}
.config-content-json {
  padding: 0;
  overflow: hidden;
}
.config-content-json > :deep(.monaco-editor) {
  flex: 1;
  min-height: 0;
}
@media (max-width: 720px) {
  .config-body :deep(.project-tabs) {
    min-inline-size: 128px;
  }
  .config-content {
    padding: var(--space-md) var(--space-lg);
  }
}
</style>
