<script setup lang="ts">
import { computed, shallowRef } from "vue";
import { useI18n } from "vue-i18n";
import type { Region3DData } from "@/lib/region-map";
import { renderDraft } from "./isometric";

const props = defineProps<{ data: Region3DData; disabled: boolean }>();
const { t } = useI18n();
const popup = shallowRef<HTMLDialogElement>();
const images = shallowRef<Record<string,string>>({});
const current = shallowRef("viewer-artwork");
const busy = shallowRef(false);
const error = shallowRef("");
const file = computed(() => current.value === "viewer-artwork" ? "Region_IsometricMap" : current.value);

/** @summary Capture the latest resolved preview on demand, leaving project files unchanged. */
async function show() {
  busy.value = true;
  error.value = "";
  images.value = {};
  current.value = "viewer-artwork";
  popup.value?.showModal();
  try {
    images.value = await renderDraft(props.data);
  } catch (cause) {
    const message = cause instanceof Error ? cause.message : String(cause);
    error.value = message === "mapEditor.isoPlots" ? t(message) : t("mapEditor.previewError") + " · " + message;
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <button type="button" class="mapui-button" :disabled="disabled || busy" @click="show">
    {{ t("mapEditor.iso") }}
  </button>
  <dialog ref="popup" :aria-label="t('mapEditor.iso')">
    <header>
      <strong>{{ t("mapEditor.iso") }}</strong>
      <select v-if="images[current]" v-model="current" :aria-label="t('mapEditor.isoRegion')">
        <option v-for="(_, key) in images" :key="key" :value="key">
          {{ key === "viewer-artwork" ? t("mapEditor.isoRegion") : key }}
        </option>
      </select>
      <a v-if="images[current]" :href="images[current]" :download="file+'.png'">{{ t("mapEditor.isoDownload") }}</a>
      <button type="button" class="mapui-button" @click="popup?.close()">{{ t("mapEditor.back") }}</button>
    </header>
    <p v-if="busy" role="status">{{ t("mapEditor.isoBusy") }}</p>
    <p v-else-if="error" role="alert">{{ error }}</p>
    <template v-else-if="images[current]">
      <img :src="images[current]" :alt="file" />
      <p>{{ t("mapEditor.isoHelp") }}</p>
    </template>
  </dialog>
</template>

<style scoped>
dialog { margin: auto; width: min(90vw, 1180px); padding: 18px; border: 1px solid #576979; border-radius: 12px; background: #142031; color: #eef4fa; }
dialog::backdrop { background: #020711aa; }
header { display: flex; align-items: center; flex-wrap: wrap; gap: 14px; margin-bottom: 12px; }
header button { margin-left: auto; }
a { color: #82e2d3; }
select { background: #25364a; color: white; padding: 6px; border-radius: 5px; }
img { display: block; width: 100%; height: min(66vh, 640px); object-fit: contain; background: #f3f5f4; border-radius: 6px; }
p { margin: 12px 0 0; }
</style>
