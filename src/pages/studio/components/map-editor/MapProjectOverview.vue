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
    value:
      props.manifest.workflow === "half-coast"
        ? t("mapEditor.coastRecipe")
        : String(props.manifest.workflow ?? ""),
  },
]);
const fields = [
  "regionName",
  "regionDescription",
  "cityName",
  "cityDescription",
];
</script>
<template>
  <div class="map-overview">
    <details open>
      <summary>{{ t("mapEditor.basic") }}</summary>
      <dl>
        <template v-for="row in basic" :key="row.label"
          ><dt>{{ row.label }}</dt>
          <dd>{{ row.value || t("mapEditor.noFile") }}</dd></template
        >
      </dl>
    </details>
    <details open>
      <summary>{{ t("mapEditor.generation") }}</summary>
      <dl>
        <dt>{{ t("mapEditor.sourceMode") }}</dt>
        <dd>{{ t(`mapEditor.${draft.generation.mode}`) }}</dd>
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
    <details open>
      <summary>{{ t("mapEditor.cities") }}</summary>
      <section v-for="city in draft.cities" :key="city.uid" class="city">
        <strong>{{
          city.nameZh || city.nameEn || t("mapEditor.newCity", { id: city.uid })
        }}</strong>
        <dl>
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
    <details open>
      <summary>{{ t("mapEditor.entries") }}</summary>
      <section
        v-for="(labels, language) in recipe.labels"
        :key="language"
        class="labels"
      >
        <strong>{{ language }}</strong>
        <dl>
          <template v-for="(label, index) in labels" :key="index"
            ><dt>{{ t(`mapEditor.${fields[index]}`) }}</dt>
            <dd>{{ label }}</dd></template
          >
        </dl>
      </section>
      <p>{{ t("mapEditor.staticImages") }}</p>
    </details>
    <details open>
      <summary>{{ t("mapEditor.dependencies") }}</summary>
      <dl>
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
details {
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  padding: 12px 14px;
  margin-bottom: 12px;
  font-size: 12px;
}
summary {
  font-weight: 600;
  cursor: pointer;
}
dl {
  display: grid;
  grid-template-columns: minmax(100px, 32%) minmax(0, 1fr);
  gap: 14px 18px;
  margin: 18px 0 4px;
}
dt {
  color: var(--muted-foreground);
}
dd {
  margin: 0;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  font-weight: 500;
}
.city,
.labels {
  margin-top: 16px;
}
.labels + .labels {
  padding-top: 16px;
  border-top: 1px solid var(--border);
}
strong {
  font-size: 11px;
  color: var(--muted-foreground);
}
p {
  font-size: 11px;
  color: var(--muted-foreground);
  line-height: 1.7;
  margin: 18px 0 0;
}
</style>
