<script setup lang="ts">
import { reactive, ref, shallowRef, watch } from "vue";
import { useI18n } from "vue-i18n";
import { command } from "@/api/tauri";
import FImageCropper from "@/components/extensions/FImageCropper.vue";
import { useToast } from "@/composables/useToast";
import FIcon from "@/components/extensions/FIcon.vue";
import type { MapRecipe } from "./mapProject";

const recipe = defineModel<MapRecipe>({ required: true });
const props = defineProps<{ project?: string; busy?: boolean }>();
const { t } = useI18n();
const toast = useToast();
const uploading = ref(false);
const previews = reactive<Record<string, string>>({});
const slots = ["thumb", "loadingBackdrop", "browseSellSheet"] as const;
type Slot = (typeof slots)[number];
const sizes = {
  thumb: [640, 400],
  loadingBackdrop: [1280, 720],
  browseSellSheet: [1280, 720],
} as const;
const picker = ref<HTMLInputElement>();
const pending = shallowRef<{ kind: Slot; file: File }>();
let selected: Slot | undefined;
watch(
  () => props.project,
  () => {
    pending.value = undefined;
    selected = undefined;
  },
);

function choose(kind: Slot) {
  if (!props.project || uploading.value || props.busy) return;
  selected = kind;
  picker.value?.click();
}
function openCrop(event: Event) {
  const input = event.target as HTMLInputElement;
  const file = input.files?.[0];
  input.value = "";
  if (file && selected) pending.value = { kind: selected, file };
}

function asset(kind: Slot): string | undefined {
  return recipe.value.images?.[kind];
}
function setImage(kind: Slot, path: string | undefined) {
  recipe.value = {
    ...recipe.value,
    images: { ...(recipe.value.images ?? {}), [kind]: path },
  };
}
async function preview(kind: Slot) {
  const relative = asset(kind);
  const project = props.project;
  if (!props.project || !relative) {
    previews[kind] = "";
    return;
  }
  try {
    const result = await command<{ data: string | null }>("code_flow", {
      request: {
        project: props.project,
        action: "read-map-image",
        payload: { asset: relative },
      },
    });
    if (project === props.project && relative === asset(kind))
      previews[kind] = result.data ?? "";
  } catch {
    if (project === props.project && relative === asset(kind))
      previews[kind] = "";
  }
}
for (const kind of slots) {
  watch(
    () => [props.project, asset(kind)] as const,
    () => void preview(kind),
    { immediate: true },
  );
}
async function upload(dataUrl: string) {
  const project = props.project;
  const kind = pending.value?.kind;
  if (!kind || !project || props.busy || uploading.value) return;
  uploading.value = true;
  try {
    const imported = await command<{ asset: string }>("code_flow", {
      request: {
        project: props.project,
        action: "import-map-image",
        payload: { kind, croppedPng: dataUrl.split(",")[1] },
      },
    });
    if (project === props.project) setImage(kind, imported.asset);
  } catch {
    toast.error(t("mapEditor.mapImages.uploadFailed"));
  } finally {
    uploading.value = false;
  }
}
function clear(kind: Slot) {
  setImage(kind, undefined);
}
</script>
<template>
  <section class="map-images">
    <p class="mapui-hint">{{ t("mapEditor.mapImages.hint") }}</p>
    <input
      ref="picker"
      hidden
      type="file"
      accept="image/png,image/jpeg,image/webp"
      @change="openCrop"
    />
    <FImageCropper
      v-if="pending"
      open
      :file="pending.file"
      :title="
        t('imageCrop.title') + ' · ' + t('mapEditor.mapImages.' + pending.kind)
      "
      :width="sizes[pending.kind][0]"
      :height="sizes[pending.kind][1]"
      @cropped="upload"
      @update:open="!$event && (pending = undefined)"
    />
    <div class="map-images-grid">
      <article v-for="kind in slots" :key="kind" class="map-image-card">
        <header>
          <strong>{{ t(`mapEditor.mapImages.${kind}`) }}</strong>
          <small>{{ sizes[kind].join(" × ") }} px</small>
        </header>
        <button
          type="button"
          class="map-image-preview"
          :disabled="busy || uploading"
          :title="t('mapEditor.mapImages.upload')"
          :aria-label="
            t('mapEditor.mapImages.upload') +
            ' · ' +
            t('mapEditor.mapImages.' + kind)
          "
          :style="{ aspectRatio: sizes[kind].join('/') }"
          @click="choose(kind)"
        >
          <img
            v-if="previews[kind]"
            :src="previews[kind]"
            :alt="t(`mapEditor.mapImages.${kind}`)"
          />
          <span v-else class="map-image-empty">
            <FIcon name="Image" :size="22" aria-label="" />
            {{ t("mapEditor.mapImages.upload") }}
          </span>
        </button>
        <div class="map-image-actions">
          <code>{{
            asset(kind) || t("mapEditor.mapImages.builderDefault")
          }}</code>
          <button
            type="button"
            class="mapui-button"
            :disabled="busy || uploading || !asset(kind)"
            @click="clear(kind)"
          >
            {{ t("mapEditor.mapImages.clear") }}
          </button>
        </div>
      </article>
    </div>
  </section>
</template>
<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.map-images {
  display: flex;
  flex-direction: column;
  gap: var(--space-lg);
}
.map-images-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(240px, 1fr));
  gap: var(--space-lg);
}
.map-image-card {
  display: flex;
  flex-direction: column;
  gap: var(--space-md);
  padding: var(--space-md);
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  background: var(--surface-2, var(--surface));
}
.map-image-card header {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: var(--space-md);
}
.map-image-card small {
  color: var(--muted-foreground);
  font-size: var(--text-micro);
}
.map-image-preview {
  width: 100%;
  grid-template-rows: minmax(0, 1fr);
  grid-template-columns: minmax(0, 1fr);
  display: grid;
  place-items: center;
  overflow: hidden;
  padding: 0;
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  background: var(--surface);
  cursor: pointer;
}
.map-image-preview img {
  width: 100%;
  height: 100%;
  object-fit: contain;
}
.map-image-empty {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: var(--space-sm);
  color: var(--muted-foreground);
  font-size: var(--text-caption);
}
.map-image-actions {
  margin-top: auto;
  display: flex;
  align-items: center;
  gap: var(--space-md);
}
.map-image-actions code {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: var(--text-micro);
  color: var(--muted-foreground);
}
</style>
