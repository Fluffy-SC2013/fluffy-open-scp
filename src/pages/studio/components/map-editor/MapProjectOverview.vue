<script setup lang="ts">
import { computed } from "vue";
import { useI18n } from "vue-i18n";
import type { MapDraft, MapRecipe } from "./mapProject";
const props = defineProps<{
  draft: MapDraft;
  recipe: MapRecipe;
  metadata: Record<string, string>;
  manifest: Record<string, unknown>;
}>();
const { t } = useI18n();
const basic = computed(() => [
  ...["name", "version", "author", "description"].map((key) => ({
    label: t(`mapEditor.${key}`),
    value: props.metadata[key],
  })),
  { label: "mod_type", value: "map" },
  {
    label: t("mapEditor.workflow"),
    value: props.manifest.map_editor
      ? t("mapEditor.title")
      : props.manifest.workflow === "half-coast"
        ? t("mapEditor.coastRecipe")
        : String(props.manifest.workflow ?? ""),
  },
]);
/** The coast recipe fixes its own terrain; every other source spans base ± relief. */
const relief = computed(
  () =>
    props.draft.generation.mode !== "coastal" &&
    (!props.draft.generation.nativeHeights || !!props.draft.generation.realistic),
);
const fields = [
  "regionName",
  "regionDescription",
  "cityName",
  "cityDescription",
];
</script>
<template>
  <div class="map-overview">
    <details open class="mapui-card">
      <summary class="mapui-card-title">
        {{ t("mapEditor.generation") }}
      </summary>
      <dl class="mapui-kv">
        <dt>{{ t("mapEditor.sourceMode") }}</dt>
        <dd>{{ draft.generation.realistic ? t("mapGeneration.landscape") : t(`mapEditor.${draft.generation.mode}`) }}</dd>
        <dt>{{ t("mapEditor.biome") }}</dt>
        <dd>{{ t(`mapEditor.biomes.${draft.biome ?? "temperate"}`) }}</dd>
        <template
          v-if="
            draft.generation.nativeHeights &&
            draft.generation.mode !== 'coastal'
          "
        >
          <dt>{{ t("mapEditor.elevationMode") }}</dt>
          <dd>{{ t("mapEditor.nativeElevation") }}</dd>
          <template v-if="draft.generation.maxElevation !== undefined">
            <dt>{{ t("mapEditor.maximumElevation") }}</dt>
            <dd>{{ draft.generation.maxElevation }}</dd>
          </template>
        </template>
        <template v-if="relief">
          <dt>{{ t("mapEditor.base") }}</dt>
          <dd>{{ draft.generation.base }}</dd>
          <dt>{{ t("mapEditor.amplitude") }}</dt>
          <dd>{{ draft.generation.amplitude }}</dd>
        </template>
        <dt>{{ t("mapEditor.seed") }}</dt>
        <dd>{{ draft.generation.seed }}</dd>
        <dt>{{ t("mapEditor.meters") }}</dt>
        <dd>{{ draft.sideMeters }}</dd>
        <dt>{{ t("mapEditor.seaLevel") }}</dt>
        <dd>{{ draft.seaLevel }}</dd>
        <template v-if="draft.generation.mode === 'grayscale'"
          ><dt>{{ t("mapEditor.grayAsset") }}</dt>
          <dd>
            {{ draft.generation.asset || t("mapEditor.noFile") }}
          </dd></template
        >
      </dl>
    </details>
    <details open class="mapui-card">
      <summary class="mapui-card-title">{{ t("mapEditor.basic") }}</summary>
      <dl class="mapui-kv">
        <template v-for="row in basic" :key="row.label"
          ><dt>{{ row.label }}</dt>
          <dd>{{ row.value || t("mapEditor.noFile") }}</dd></template
        >
      </dl>
    </details>
    <details open class="mapui-card">
      <summary class="mapui-card-title">{{ t("mapEditor.cities") }}</summary>
      <section v-for="city in draft.cities" :key="city.uid" class="city">
        <strong class="mapui-card-title">{{
          city.nameZh || city.nameEn || t("mapEditor.newCity", { id: city.uid })
        }}</strong>
        <dl class="mapui-kv">
          <dt>{{ t("mapEditor.nameZh") }}</dt>
          <dd>{{ city.nameZh }}</dd>
          <dt>{{ t("mapEditor.nameEn") }}</dt>
          <dd>{{ city.nameEn }}</dd>
          <dt>{{ t("mapEditor.x") }}</dt>
          <dd>{{ city.x }}</dd>
          <dt>{{ t("mapEditor.y") }}</dt>
          <dd>{{ city.y }}</dd>
          <dt>{{ t("mapEditor.citySize") }}</dt>
          <dd>{{ city.size }}</dd>
        </dl>
      </section>
    </details>
    <details open class="mapui-card">
      <summary class="mapui-card-title">{{ t("mapEditor.entries") }}</summary>
      <section
        v-for="(labels, language) in recipe.labels"
        :key="language"
        class="labels"
      >
        <strong class="mapui-card-title">{{ language }}</strong>
        <dl class="mapui-kv">
          <template v-for="(label, index) in labels" :key="index"
            ><dt>{{ t(`mapEditor.${fields[index]}`) }}</dt>
            <dd>{{ label }}</dd></template
          >
        </dl>
      </section>
      <p class="mapui-hint">{{ t("mapEditor.staticImages") }}</p>
    </details>
    <details open class="mapui-card">
      <summary class="mapui-card-title">
        {{ t("mapEditor.dependencies") }}
      </summary>
      <dl class="mapui-kv">
        <template
          v-for="(path, key) in { ...recipe.sources, ...recipe.shared_sources }"
          :key="key"
          ><dt>{{ t(`mapEditor.sourceFiles.${key}`) }}</dt>
          <dd>{{ path || t("mapEditor.noFile") }}</dd></template
        >
      </dl>
    </details>
  </div>
</template>
<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.map-overview {
  display: grid;
  min-width: 0;
}
.city + .city,
.labels + .labels {
  margin-top: 12px;
  padding-top: var(--space-lg);
  border-top: 1px solid var(--border);
}
.city > strong,
.labels > strong {
  display: block;
  margin-bottom: 6px;
  cursor: default;
}
.labels + .mapui-hint {
  margin-top: 12px;
}
</style>
