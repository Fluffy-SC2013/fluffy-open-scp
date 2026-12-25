<script setup lang="ts">
import { computed, ref } from "vue";
import { useI18n } from "vue-i18n";
import FSelect from "@/components/ui/FSelect.vue";
import { pixelMural, muralKinds, type MuralKind } from "@/lib/raster-editor/pixelMural";
import { graffitiDisplayPixels, graffitiPalette } from "@/lib/raster-editor/graffitiPaint";
import { encodeRgbaPng } from "@/lib/raster-editor/png";
import { rgbaToBase64 } from "@/lib/raster-editor/encoders";

defineProps<{ disabled: boolean }>();
const emit = defineEmits<{ apply: [kind: MuralKind, seed: number] }>();
const { t } = useI18n();
const key = "studio.assetWorkbench.decalArt.";
const kind = ref<MuralKind>("bot");
const seed = ref(2076);
const variants = computed(() => {
  if (!Number.isInteger(seed.value) || seed.value < 0 || seed.value > 0xffffffff) return [];
  return Array.from({ length: 4 }, (_, i) => {
    const n = (seed.value + i) >>> 0;
    const { width, height, pixels } = pixelMural(kind.value,n);
    const png = encodeRgbaPng(width,height,graffitiDisplayPixels(pixels,graffitiPalette));
    return { n, url: "data:image/png;base64," + rgbaToBase64(new Uint8ClampedArray(png)) };
  });
});
</script>
<template>
  <details>
    <summary>{{ t(key + 'pixelArt') }}</summary>
    <fieldset :disabled="disabled">
      <FSelect v-model="kind" :aria-label="t(key + 'pixelArt')" :options="muralKinds.map(value => ({value, label:t(key + value)}))" />
      <input v-model.number="seed" :aria-label="t('rasterEditor.autoGround.seed')" type="number" min="0" max="4294967295" />
      <button type="button" @click="seed = (Number(seed)+4) >>> 0">{{ t('rasterEditor.autoGround.shuffle') }}</button>
      <button v-for="{n,url} in variants" :key="n" type="button" @click="emit('apply',kind,n)">
        <img :src="url" alt="" />#{{ n }}
      </button>
    </fieldset>
  </details>
</template>
<style scoped>
summary { cursor: pointer; padding: 10px 0; font-weight: 600; }
fieldset { display: grid; grid-template-columns: repeat(2, minmax(0,1fr)); gap: 6px; border: 0; padding: 0; min-width: 0; }
fieldset > :first-child { grid-column: 1 / -1; }
input, button { min-width: 0; background: var(--background); color: var(--foreground); border: 1px solid var(--border); border-radius: 5px; padding: 6px; }
button:enabled:hover { cursor: pointer; border-color: var(--brand); }
img { width: 100%; height: 64px; object-fit: contain; image-rendering: pixelated; display: block; }
</style>
