<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import FSelect from "@/components/ui/FSelect.vue";
import {
  generateSign,
  signCaptions,
  signPalettes,
  type SignRecipe,
} from "@/lib/raster-editor/generateSign";
import { captionLines } from "@/lib/raster-editor/signCaption";
import { signDisplayPixels } from "@/lib/raster-editor/signPaint";
import { rgbaToBase64 } from "@/lib/raster-editor/encoders";
import { encodeRgbaPng } from "@/lib/raster-editor/png";

const props = defineProps<{
  recipe?: SignRecipe;
  disabled: boolean;
  image: { pixels: Uint8ClampedArray } | null;
  graffiti: boolean;
  layersLocked: boolean;
  canPaint: boolean;
}>();
const emit = defineEmits<{
  apply: [recipe: SignRecipe];
  paint: [text: string];
}>();
const { t } = useI18n();
const label = (key: string) => t("studio.assetWorkbench.decalArt." + key);
const mode = ref(0);
const seed = ref(2076);
const palette = ref(0);
const text = ref("");
const free = ref(false);
const expanded = ref(false);
const usingTemplate = computed(() => !!props.recipe || !free.value);
const lines = computed(() => captionLines(text.value));
const invalidSeed = computed(
  () =>
    !Number.isInteger(seed.value) || seed.value < 0 || seed.value > 0xffffffff,
);
const blocked = computed(
  () =>
    props.disabled ||
    (usingTemplate.value
      ? props.layersLocked ||
        !lines.value ||
        (!props.recipe && invalidSeed.value)
      : !props.image || !props.canPaint || !text.value.trim()),
);
watch(
  () => [props.recipe, props.image, props.graffiti] as const,
  ([recipe, image]) => {
    mode.value = recipe?.mode ?? 0;
    palette.value = recipe?.palette ?? 0;
    if (!recipe || (recipe.seed - seed.value) >>> 0 >= 6)
      seed.value = recipe?.seed ?? 2076;
    free.value = !recipe && (props.graffiti || !!image?.pixels.some(Boolean));
    expanded.value = !recipe && !free.value;
    text.value = recipe
      ? [recipe.word, recipe.sub].filter(Boolean).join("\n")
      : free.value
        ? ""
        : signCaptions[0].join("\n");
  },
  { immediate: true },
);

function switchTextMode(hand: boolean) {
  if (hand && text.value === signCaptions[mode.value].join("\n"))
    text.value = "";
  if (!hand && !text.value.trim())
    text.value = signCaptions[mode.value].join("\n");
  free.value = hand;
  expanded.value = !hand;
}
function selectLayout(value: string) {
  if (text.value === signCaptions[mode.value].join("\n") && !props.recipe)
    text.value = signCaptions[Number(value)].join("\n");
  mode.value = Number(value);
}
function roll() {
  seed.value = crypto.getRandomValues(new Uint32Array(1))[0];
}
function recipeAt(n: number): SignRecipe {
  return {
    mode: mode.value,
    palette: palette.value,
    seed: n >>> 0,
    ...lines.value!,
  };
}
function apply() {
  if (blocked.value) return;
  if (!usingTemplate.value) return emit("paint", text.value.trim());
  // Browsing another batch must never change the selected design on rename.
  emit(
    "apply",
    props.recipe ? { ...props.recipe, ...lines.value! } : recipeAt(seed.value),
  );
}
const variants = computed(() => {
  if (
    invalidSeed.value ||
    !expanded.value ||
    !usingTemplate.value ||
    !lines.value
  )
    return [];
  return Array.from({ length: 6 }, (_, i) => {
    const recipe = recipeAt(seed.value + i);
    const { width, height, pixels, colors } = generateSign(recipe);
    const png = encodeRgbaPng(width, height, signDisplayPixels(pixels, colors));
    return {
      recipe,
      url: "data:image/png;base64," + rgbaToBase64(new Uint8ClampedArray(png)),
    };
  });
});
</script>

<template>
  <section v-if="image || !graffiti" class="composer">
    <form class="caption" @submit.prevent="apply">
      <div v-if="image && !recipe" class="pair">
        <button
          type="button"
          :aria-pressed="free"
          @click="switchTextMode(true)"
        >
          {{ label("freeText") }}
        </button>
        <button
          type="button"
          :aria-pressed="!free"
          @click="switchTextMode(false)"
        >
          {{ label("templates") }}
        </button>
      </div>
      <label>
        <strong>{{
          t(
            graffiti
              ? "rasterEditor.graffiti.lettering"
              : "rasterEditor.sign.lettering",
          )
        }}</strong>
        <small v-if="recipe"
          >{{ label("layout" + recipe.mode) }} · #{{ recipe.seed }}</small
        >
        <textarea
          v-model="text"
          class="sign-control"
          rows="2"
          :disabled="disabled"
          maxlength="240"
          :placeholder="
            usingTemplate
              ? signCaptions[mode].join(' ')
              : t('rasterEditor.sign.letteringPlaceholder')
          "
          @keydown.ctrl.enter.prevent="apply"
        />
      </label>
      <small v-if="usingTemplate" role="status">{{
        label(
          layersLocked
            ? "lockedSign"
            : text.trim() && !lines
              ? "invalidText"
              : "caption",
        )
      }}</small>
      <button type="submit" class="primary" :disabled="blocked">
        {{
          usingTemplate
            ? label(recipe ? "replaceText" : "createSign")
            : t("rasterEditor.sign.addLettering")
        }}
      </button>
    </form>
    <template v-if="usingTemplate">
      <button
        class="toggle"
        type="button"
        :aria-expanded="expanded"
        @click="expanded = !expanded"
      >
        {{ label("generate") }} <span>{{ expanded ? "−" : "+" }}</span>
      </button>
      <fieldset v-if="expanded" :disabled="disabled || layersLocked">
        <FSelect
          :model-value="String(mode)"
          :aria-label="label('layout')"
          :disabled="disabled || layersLocked"
          :options="
            signCaptions.map((_, i) => ({
              label: label('layout' + i),
              value: String(i),
            }))
          "
          @update:model-value="selectLayout(String($event))"
        />
        <div class="pair">
          <input
            v-model.number="seed"
            class="sign-control"
            type="number"
            min="0"
            max="4294967295"
            :aria-label="label('seed')"
          />
          <button type="button" @click="roll">{{ label("roll") }}</button>
        </div>
        <div class="palettes">
          <button
            v-for="(colors, i) in signPalettes"
            :key="i"
            type="button"
            :aria-pressed="i === palette"
            :aria-label="label('palette') + ' ' + (i + 1)"
            @click="palette = i"
          >
            <span v-for="c in colors" :key="c" :style="{ background: c }" />
          </button>
        </div>
        <div class="pair variants">
          <button
            v-for="v in variants"
            :key="v.recipe.seed"
            type="button"
            :disabled="blocked"
            :aria-pressed="
              recipe?.seed === v.recipe.seed &&
              recipe.mode === mode &&
              recipe.palette === palette
            "
            :title="label('choose') + ' #' + v.recipe.seed"
            @click="emit('apply', v.recipe)"
          >
            <img :src="v.url" alt="" />#{{ v.recipe.seed }}
          </button>
        </div>
      </fieldset>
    </template>
  </section>
</template>
<style scoped>
.composer,
form,
fieldset {
  display: grid;
  gap: 8px;
  border: 0;
  padding: 0;
  min-width: 0;
  margin: 0;
}
.composer {
  margin-bottom: 16px;
}
label {
  display: grid;
  gap: 5px;
}
textarea.sign-control {
  width: 100%;
  height: auto;
  resize: vertical;
  padding: 8px;
  line-height: 1.45;
}
.pair,
.palettes {
  display: grid;
  gap: 5px;
  grid-template-columns: repeat(2, minmax(0, 1fr));
}
.palettes {
  grid-template-columns: repeat(5, minmax(0, 1fr));
}
button {
  background: var(--surface);
  color: inherit;
  padding: 6px;
  border: 1px solid var(--border);
  border-radius: 5px;
  cursor: pointer;
}
button:disabled {
  opacity: 0.5;
  cursor: default;
}
button:hover,
button[aria-pressed="true"] {
  border-color: var(--primary);
}
button[aria-pressed="true"] {
  background: var(--accent);
}
.primary {
  background: var(--primary);
  color: var(--primary-foreground);
  font-weight: 600;
}
.toggle {
  display: flex;
  justify-content: space-between;
  background: none;
  font-weight: 600;
  border: 0;
  padding: 5px 0;
}
.palettes span {
  display: inline-block;
  width: 25%;
  height: 17px;
  vertical-align: middle;
}
img {
  display: block;
  width: 100%;
  height: 50px;
  object-fit: contain;
  image-rendering: pixelated;
}
small {
  color: var(--muted-foreground);
}
input {
  min-width: 0;
}
</style>
