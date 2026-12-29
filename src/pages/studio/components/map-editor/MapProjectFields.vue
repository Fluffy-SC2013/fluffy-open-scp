<script setup lang="ts">
import { useI18n } from "vue-i18n";
import { Switch } from "@/components/ui/switch";
import FSelect from "@/components/ui/FSelect.vue";
import MapSourceSetup from "./MapSourceSetup.vue";
import { isExpanded8kDraft, cityExtent, isRequiredLanguage, entryFields } from "./mapBuildLimits";
import {
  setSeaLevel,
  setBiome,
  mapBiomes,
  clone,
  type MapDraft,
  type MapRecipe,
  type MapCity,
} from "./mapProject";
const draft = defineModel<MapDraft>({ required: true });
const recipe = defineModel<MapRecipe>("recipe");
const city = defineModel<MapCity>("city");
defineProps<{
  section: "biome" | "size" | "cities" | "entries" | "dependencies";
  disabled?: boolean;
  project?: string;
}>();
const emit = defineEmits<{
  chooseSource: [group: "sources" | "shared_sources", key: string];
}>();
const { t } = useI18n();
const languages = ["zh-CN", "en-US", "zh-TW"];
function number(event: Event) {
  return Number((event.target as HTMLInputElement).value);
}
function updateCity(key: keyof MapCity, value: number | string) {
  if (city.value) city.value = { ...city.value, [key]: value };
}
function label(language: string, index: number, event: Event) {
  if (!recipe.value) return;
  const next = clone(recipe.value);
  next.labels[language] ??= ["", "", "", ""];
  next.labels[language]![index] = (event.target as HTMLInputElement).value;
  recipe.value = next;
  if (
    index === 2 &&
    draft.value.cities.length === 1 &&
    ["zh-CN", "en-US"].includes(language)
  ) {
    const key = language === "zh-CN" ? "nameZh" : "nameEn";
    draft.value = {
      ...draft.value,
      cities: draft.value.cities.map((city) => ({
        ...city,
        [key]: (event.target as HTMLInputElement).value,
      })),
    };
  }
}
</script>
<template>
  <fieldset
    class="mapui-form map-fields"
    :class="{ 'mapui-form-pair': section === 'size' }"
    :disabled="disabled"
  >
    <template v-if="section === 'biome'">
      <label class="mapui-field mapui-span"
        >{{ t("mapEditor.biome")
        }}<FSelect
          :model-value="draft.biome ?? 'temperate'"
          :disabled="disabled"
          :aria-label="t('mapEditor.biome')"
          :options="
            mapBiomes.map((value) => ({
              value,
              label: t(`mapEditor.biomes.${value}`),
            }))
          "
          @update:model-value="
            (value) => {
              const next = clone(draft);
              setBiome(next, value);
              draft = next;
            }
          "
      /></label>
      <p class="mapui-hint mapui-span">{{ t("mapEditor.biomeHint") }}</p>
    </template>
    <template v-else-if="section === 'size'">
      <label class="mapui-field"
        >{{ t("mapEditor.meters")
        }}<FSelect
          :model-value="String(draft.sideMeters)"
          :options="[{ value: String(draft.sideMeters), label: `${draft.sideMeters} × ${draft.sideMeters} m` }]"
          disabled
          :aria-label="t('mapEditor.meters')"
      /></label>
      <label class="mapui-field"
        >{{ t("mapEditor.seaLevel")
        }}<input
          type="number"
          :value="draft.seaLevel"
          @change="
            (event) => {
              const next = clone(draft);
              setSeaLevel(next, number(event));
              draft = next;
            }
          "
      /></label>
      <label class="mapui-field"
        >{{ t("mapEditor.terrainOffset")
        }}<input
          type="number"
          step="16"
          :value="draft.generation.offset ?? 0"
          @change="
            (event) => {
              const next = clone(draft);
              next.generation.offset = number(event);
              draft = next;
            }
          "
      /></label>
      <p class="mapui-hint mapui-span">{{ t('mapEditor.sizeSupportHint') }}</p>
      <p class="mapui-hint mapui-span">
        {{ t(isExpanded8kDraft(draft) ? 'mapEditor.expandedMapNotice' : 'mapEditor.retailRegionNotice') }}
      </p>
      <template v-if="isExpanded8kDraft(draft)">
        <label class="mapui-field mapui-switch mapui-span">
          {{ t("mapEditor.autoClearAbandonedRci") }}
          <Switch
            :model-value="false"
            disabled
            :aria-label="t('mapEditor.autoClearAbandonedRci')"
          />
        </label>
        <p class="mapui-hint mapui-span">{{ t("mapEditor.rciCleanupHint") }}</p>
      </template>
      <p class="mapui-hint mapui-span">{{ t("mapEditor.seaLevelHint") }}</p>
      <p class="mapui-hint mapui-span">
        {{ t("mapEditor.terrainOffsetHint") }}
      </p>
    </template>
    <template v-else-if="section === 'cities' && city">
      <label class="mapui-field">
        {{ t('mapEditor.citySize') }}
        <FSelect
          :model-value="String(city.width ?? city.size)"
          :options="[{ value: String(city.width ?? city.size), label: cityExtent(city).join(' × ') + ' m' }]"
          disabled
          :aria-label="t('mapEditor.citySize')"
        />
      </label>
      <label
        v-for="field in ['nameZh', 'nameEn'] as const"
        :key="field"
        class="mapui-field"
        >{{ t(`mapEditor.${field}`)
        }}<input
          :value="city[field]"
          @input="updateCity(field, ($event.target as HTMLInputElement).value)"
      /></label>
      <label
        v-for="field in ['x', 'y'] as const"
        :key="field"
        class="mapui-field"
        >{{ t(`mapEditor.${field}`)
        }}<input
          type="number"
          disabled
          :value="city[field]"
      /></label>
      <p class="mapui-hint mapui-span">{{ t('mapEditor.citySizeSupportHint') }}</p>
    </template>
    <template v-else-if="section === 'entries' && recipe">
      <label class="mapui-field"
        >{{ t("mapEditor.language")
        }}<FSelect
          :model-value="recipe.language"
          :disabled="disabled"
          :aria-label="t('mapEditor.language')"
          :options="
            languages.map((value) => ({
              value,
              label: value,
            }))
          "
          @update:model-value="
            (value) => recipe && (recipe = { ...recipe, language: value })
          "
      /></label>
      <section
        v-for="language in languages"
        :key="language"
        class="mapui-card mapui-span field-group"
      >
        <strong class="mapui-card-title">{{ language }}
          {{ t(isRequiredLanguage(language, recipe.language) ? "studioSetup.creation.required" : "studioSetup.creation.optional") }}
        </strong>
        <div class="mapui-form">
          <label
            v-for="(field, index) in entryFields"
            :key="field"
            class="mapui-field"
            :class="{ 'mapui-from-second': index % 2 === 1 }"
            >{{ t(`mapEditor.${field}`)
            }}<input
              :aria-required="isRequiredLanguage(language, recipe.language)"
              :value="recipe.labels[language]?.[index] ?? ''"
              @input="label(language, index, $event)"
          /></label>
        </div>
      </section>
    </template>
    <template v-else-if="section === 'dependencies' && recipe">
      <MapSourceSetup v-model="recipe" :project="project" :disabled="disabled" @choose-source="(group,key) => emit('chooseSource',group,key)" />
    </template>
  </fieldset>
</template>
<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.mapui-card-title {
  cursor: default;
}
.field-group > .mapui-form {
  margin-top: 10px;
}
</style>
