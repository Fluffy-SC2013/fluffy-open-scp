<script setup lang="ts">
import { useI18n } from "vue-i18n";
import FSelect from "@/components/ui/FSelect.vue";
import {
  resizeMap,
  clone,
  type MapDraft,
  type MapRecipe,
  type MapCity,
} from "./mapProject";
const draft = defineModel<MapDraft>({ required: true });
const recipe = defineModel<MapRecipe>("recipe");
const city = defineModel<MapCity>("city");
defineProps<{
  section: "generation" | "size" | "cities" | "entries" | "dependencies";
  disabled?: boolean;
}>();
const emit = defineEmits<{
  importHeight: [];
  chooseSource: [group: "sources" | "shared_sources", key: string];
}>();
const { t } = useI18n();
function number(event: Event) {
  return Number((event.target as HTMLInputElement).value);
}
function generation(key: keyof MapDraft["generation"], value: string | number) {
  if (
    key === "mode" &&
    value === "grayscale" &&
    !draft.value.generation.asset
  ) {
    emit("importHeight");
    return;
  }
  draft.value = {
    ...draft.value,
    generation: { ...draft.value.generation, [key]: value },
  };
}
function updateCity(key: keyof MapCity, value: number | string) {
  if (city.value) city.value = { ...city.value, [key]: value };
}
function label(language: string, index: number, event: Event) {
  if (!recipe.value) return;
  const next = clone(recipe.value);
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
  <fieldset class="map-fields" :disabled="disabled">
    <template v-if="section === 'generation'">
      <label
        >{{ t("mapEditor.sourceMode")
        }}<FSelect
          :model-value="draft.generation.mode"
          :disabled="disabled"
          :aria-label="t('mapEditor.sourceMode')"
          :options="
            ['coastal', 'noise', 'grayscale'].map((value) => ({
              value,
              label: t(`mapEditor.${value}`),
            }))
          "
          @update:model-value="(value) => generation('mode', value)"
      /></label>
      <label v-if="draft.generation.mode !== 'grayscale'"
        >{{ t("mapEditor.seed")
        }}<input
          type="number"
          min="0"
          max="4294967295"
          step="1"
          :value="draft.generation.seed"
          @change="generation('seed', number($event))"
      /></label>
      <template v-if="draft.generation.mode !== 'coastal'">
        <label
          >{{ t("mapEditor.amplitude")
          }}<input
            type="number"
            min="0.1"
            max="512"
            :value="draft.generation.amplitude"
            @change="generation('amplitude', number($event))"
        /></label>
        <label v-if="draft.generation.mode === 'noise'"
          >{{ t("mapEditor.frequency")
          }}<input
            type="number"
            min="0.001"
            max="128"
            :value="draft.generation.frequency"
            @change="generation('frequency', number($event))"
        /></label>
      </template>
      <template v-if="draft.generation.mode === 'grayscale'"
        ><button type="button" @click="emit('importHeight')">
          {{ t("mapEditor.importHeight") }}</button
        ><label
          >{{ t("mapEditor.grayAsset")
          }}<input :value="draft.generation.asset" readonly /></label
      ></template>
    </template>
    <template v-else-if="section === 'size'">
      <label
        >{{ t("mapEditor.meters")
        }}<input
          type="number"
          min="2048"
          max="32768"
          step="256"
          :value="draft.sideMeters"
          @change="
            (event) => {
              const next = clone(draft);
              resizeMap(next, number(event));
              draft = next;
            }
          "
      /></label>
      <label
        >{{ t("mapEditor.seaLevel")
        }}<input
          type="number"
          min="-1000"
          max="1000"
          :value="draft.seaLevel"
          @change="draft = { ...draft, seaLevel: number($event) }"
      /></label>
    </template>
    <template v-else-if="section === 'cities' && city">
      <label v-for="field in ['nameZh', 'nameEn'] as const" :key="field"
        >{{ t(`mapEditor.${field}`)
        }}<input
          :value="city[field]"
          @input="updateCity(field, ($event.target as HTMLInputElement).value)"
      /></label>
      <label v-for="field in ['x', 'y', 'size'] as const" :key="field"
        >{{ t(`mapEditor.${field === "size" ? "citySize" : field}`)
        }}<input
          type="number"
          :min="field === 'size' ? 256 : -(draft.sideMeters - city.size) / 2"
          :max="
            field === 'size'
              ? draft.sideMeters -
                2 * Math.max(Math.abs(city.x), Math.abs(city.y))
              : (draft.sideMeters - city.size) / 2
          "
          step="16"
          :value="city[field]"
          @change="updateCity(field, number($event))"
      /></label>
    </template>
    <template v-else-if="section === 'entries' && recipe">
      <label
        >{{ t("mapEditor.language")
        }}<FSelect
          :model-value="recipe.language"
          :disabled="disabled"
          :aria-label="t('mapEditor.language')"
          :options="
            ['zh-CN', 'en-US', 'zh-TW'].map((value) => ({
              value,
              label: value,
            }))
          "
          @update:model-value="
            (value) => recipe && (recipe = { ...recipe, language: value })
          "
      /></label>
      <section
        v-for="language in ['zh-CN', 'en-US', 'zh-TW']"
        :key="language"
        class="field-group"
      >
        <strong>{{ language }}</strong
        ><label
          v-for="(field, index) in [
            'regionName',
            'regionDescription',
            'cityName',
            'cityDescription',
          ]"
          :key="field"
          >{{ t(`mapEditor.${field}`)
          }}<input
            :value="recipe.labels[language]?.[index] ?? ''"
            @input="label(language, index, $event)"
        /></label>
      </section>
      <p class="map-note">{{ t("mapEditor.staticImages") }}</p>
    </template>
    <template v-else-if="section === 'dependencies' && recipe">
      <section
        v-for="group in ['sources', 'shared_sources'] as const"
        :key="group"
        class="field-group"
      >
        <strong>{{
          t(`mapEditor.${group === "sources" ? "sources" : "sharedSources"}`)
        }}</strong
        ><label v-for="(path, key) in recipe[group]" :key="key"
          ><span>{{ t(`mapEditor.sourceFiles.${key}`) }}</span
          ><span class="file-input"
            ><input
              :value="path"
              :aria-label="t(`mapEditor.sourceFiles.${key}`)"
              readonly
            /><button
              type="button"
              :title="t('mapEditor.choose')"
              :aria-label="`${t('mapEditor.choose')} ${key}`"
              @click="emit('chooseSource', group, String(key))"
            >
              …
            </button></span
          ></label
        >
      </section>
    </template>
  </fieldset>
</template>
<style scoped>
.map-fields {
  display: grid;
  gap: 14px;
  border: 0;
  padding: 14px;
  margin: 0;
  min-inline-size: 0;
}
.map-fields label {
  display: grid;
  gap: 6px;
  font-size: 12px;
  color: var(--muted-foreground);
}
.map-fields input,
.map-fields select {
  box-sizing: border-box;
  width: 100%;
  min-width: 0;
  height: 30px;
  padding: 4px 8px;
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  background: var(--surface);
  color: var(--foreground);
  font: inherit;
}
.map-fields button {
  background: var(--surface-hover);
  color: var(--foreground);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  padding: 6px 10px;
  cursor: pointer;
}
.field-group {
  display: grid;
  gap: 12px;
  min-width: 0;
}
.field-group + .field-group {
  padding-top: 16px;
  border-top: 1px solid var(--border);
}
.field-group strong {
  font-size: 12px;
  color: var(--foreground);
}
.file-input {
  display: flex;
  gap: 4px;
  min-width: 0;
}
.map-note {
  font-size: 11px;
  line-height: 1.7;
  color: var(--muted-foreground);
  margin: 0;
}
input:focus-visible,
select:focus-visible,
button:focus-visible {
  outline: 2px solid var(--primary);
  outline-offset: 2px;
}
</style>
