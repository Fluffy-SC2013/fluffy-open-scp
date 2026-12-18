<script setup lang="ts">
import FSelect from "@/components/ui/FSelect.vue";
import { computed, ref } from "vue";
import { useI18n } from "vue-i18n";
import { generateSign, signCaptions, signPalettes, type SignRecipe } from "@/lib/raster-editor/generateSign";
import { signDisplayPixels } from "@/lib/raster-editor/signPaint";
import { rgbaToBase64 } from "@/lib/raster-editor/encoders";
import { encodeRgbaPng } from "@/lib/raster-editor/png";

const props = defineProps<{ initial?: SignRecipe; disabled: boolean }>();
const emit = defineEmits<{ apply: [recipe: SignRecipe] }>();
const { t } = useI18n();
const label = (key: string) => t("studio.assetWorkbench.decalArt." + key);
const mode = ref(0);
const seed = ref(2076);
const palette = ref(0);
const word = ref("");
const sub = ref("");
const clean = (v: string) => v.toUpperCase().replace(/[^A-Z0-9]/g, "").slice(0,9);
function changeCaption(event: Event, upper: boolean) {
  const input = event.target as HTMLInputElement;
  input.value = clean(input.value);
  if (upper) word.value = input.value;
  else sub.value = input.value;
}
const initial = props.initial;
if (initial && Number.isInteger(initial.mode) && signCaptions[initial.mode] && signPalettes[initial.palette]
    && typeof initial.word === "string" && typeof initial.sub === "string") {
  mode.value = initial.mode;
  seed.value = initial.seed >>> 0;
  palette.value = initial.palette;
  word.value = clean(initial.word);
  sub.value = clean(initial.sub);
}
const variants = computed(() => Array.from({ length: 6 }, (_, i) => {
  const recipe = { mode: mode.value, seed: (Number(seed.value) + i) >>> 0, palette: palette.value,
    word: word.value || signCaptions[mode.value][0], sub: sub.value || signCaptions[mode.value][1] };
  const { width, height, pixels, colors } = generateSign(recipe);
  const png = encodeRgbaPng(width, height, signDisplayPixels(pixels, colors));
  return { recipe, url: "data:image/png;base64," + rgbaToBase64(new Uint8ClampedArray(png)) };
}));
function roll() { seed.value = crypto.getRandomValues(new Uint32Array(1))[0]; }
</script>
<template>
  <details class="generator">
    <summary>{{ label("generate") }}</summary>
    <fieldset :disabled="disabled">
      <FSelect
        :model-value="String(mode)" :aria-label="label('layout')" :disabled="disabled"
        :options="signCaptions.map((_,i) => ({ label: label('layout'+i), value: String(i) }))"
        @update:model-value="mode = Number($event)"
      />
      <small>{{ label("caption") }}</small>
      <div class="pair">
        <input class="sign-control" :value="word" :placeholder="signCaptions[mode][0]" :aria-label="label('upper')" maxlength="9" @input="changeCaption($event,true)" />
        <input class="sign-control" :value="sub" :placeholder="signCaptions[mode][1]" :aria-label="label('lower')" maxlength="9" @input="changeCaption($event,false)" />
      </div>
      <div class="pair">
        <input v-model.number="seed" class="sign-control" type="number" min="0" max="4294967295" :aria-label="label('seed')" />
        <button type="button" class="sign-control" @click="roll">{{ label('roll') }}</button>
      </div>
      <div class="palettes">
        <button
v-for="(colors,i) in signPalettes" :key="i" type="button" :aria-pressed="i===palette"
          :aria-label="label('palette')+' '+(i+1)" @click="palette=i">
          <span v-for="c in colors" :key="c" :style="{background:c}" />
        </button>
      </div>
      <div class="variants">
        <button v-for="v in variants" :key="v.recipe.seed" type="button" :title="label('apply')" @click="emit('apply',v.recipe)">
          <img :src="v.url" alt="" />#{{ v.recipe.seed }}
        </button>
      </div>
      <small>{{ label("apply") }}</small>
    </fieldset>
  </details>
</template>
<style scoped>
summary { padding:10px 0; font-weight:600; cursor:pointer; }
fieldset { display:grid; gap:8px; border:0; padding:0 0 10px; min-width:0; }
.pair,.variants,.palettes { display:grid; gap:5px; grid-template-columns:repeat(2,minmax(0,1fr)); }
.palettes { grid-template-columns:repeat(5,minmax(0,1fr)); }
button { background:#10192b; color:#c8d7ec; padding:4px; border:1px solid var(--border); border-radius:5px; cursor:pointer; overflow:hidden; font-size:11px; }
button:hover,button[aria-pressed=true] { border-color:var(--primary); }
span { display:inline-block; width:25%; height:17px; vertical-align:middle; }
img { display:block; width:100%; height:50px; object-fit:contain; image-rendering:pixelated; }
small { color:var(--muted-foreground); }
input { min-width:0; }
</style>
