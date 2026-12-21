<script setup lang="ts">
import { computed, defineAsyncComponent } from "vue";
import FIcon from "@/components/extensions/FIcon.vue";
import FSkeleton from "@/components/ui/FSkeleton.vue";
import FSpinner from "@/components/ui/FSpinner.vue";
import FTypography from "@/components/extensions/FTypography.vue";
import type {
  ResourcePreview,
  TextPreview,
  ImagePreview,
  RasterPreview,
  PropertyPreview,
  Rw4Preview,
  ErzPreview,
  EcoGamePreview,
  AudioPreview,
  VideoPreview,
  FontPreview,
} from "@/api/tauri";
import TextPreviewView from "./TextPreview.vue";
import ImagePreviewView from "./ImagePreview.vue";
import RasterPreviewView from "./RasterPreview.vue";
import PropertyPreviewView from "./PropertyPreview.vue";
import Rw4PreviewView from "./Rw4Preview.vue";
import ErzPreviewView from "./ErzPreview.vue";
import EcoGamePreviewView from "./EcoGamePreview.vue";
import AudioPreviewView from "./AudioPreview.vue";
import VideoPreviewView from "./VideoPreview.vue";
import FontPreviewView from "./FontPreview.vue";
const EffectDirectory = defineAsyncComponent(() => import("./EffectDirectory.vue"));

interface Props {
  preview: ResourcePreview | null;
  typeName?: string;
  loading?: boolean;
  error?: string;
  fill?: boolean;
}
const props = withDefaults(defineProps<Props>(), {
  typeName: "",
  loading: false,
  error: "",
});
const textPreview = computed(() =>
  props.preview?.kind === "text" ? (props.preview as TextPreview) : null,
);
const imagePreview = computed(() =>
  props.preview?.kind === "image" ? (props.preview as ImagePreview) : null,
);
const rasterPreview = computed(() =>
  props.preview?.kind === "raster" ? (props.preview as RasterPreview) : null,
);
const propertyPreview = computed(() =>
  props.preview?.kind === "property"
    ? (props.preview as PropertyPreview)
    : null,
);
const rw4Preview = computed(() =>
  props.preview?.kind === "rw4" ? (props.preview as Rw4Preview) : null,
);
const erzPreview = computed(() =>
  props.preview?.kind === "erz" ? (props.preview as ErzPreview) : null,
);
const ecoGamePreview = computed(() => props.preview?.kind === "ecogame" ? (props.preview as EcoGamePreview) : null);
const audioPreview = computed(() =>
  props.preview?.kind === "audio" ? (props.preview as AudioPreview) : null,
);
const videoPreview = computed(() =>
  props.preview?.kind === "video" ? (props.preview as VideoPreview) : null,
);
const fontPreview = computed(() =>
  props.preview?.kind === "font" ? (props.preview as FontPreview) : null,
);
const unsupported = computed(
  () =>
    props.preview !== null &&
    props.preview.kind !== "effectDirectory" &&
    !textPreview.value &&
    !imagePreview.value &&
    !rasterPreview.value &&
    !propertyPreview.value &&
    !rw4Preview.value &&
    !erzPreview.value &&
    !ecoGamePreview.value &&
    !audioPreview.value &&
    !videoPreview.value &&
    !fontPreview.value,
);
</script>

<template>
  <section
    class="resource-preview"
    :class="{ 'fill-table': fill && (propertyPreview || rw4Preview) }"
    aria-live="polite"
  >
    <div v-if="props.loading" class="preview-loading">
      <FSkeleton height="18px" width="42%" rounded />
      <FSkeleton height="12px" width="72%" />
      <FSkeleton height="12px" width="58%" />
      <FSpinner size="sm" :label="$t('common.loading')" />
    </div>
    <p v-else-if="props.error" class="preview-error" role="alert">
      {{ props.error }}
    </p>
    <TextPreviewView v-else-if="textPreview" :preview="textPreview" />
    <ImagePreviewView v-else-if="imagePreview" :preview="imagePreview" />
    <RasterPreviewView v-else-if="rasterPreview" :preview="rasterPreview" />
    <PropertyPreviewView
      v-else-if="propertyPreview"
      :preview="propertyPreview"
    />
    <Rw4PreviewView v-else-if="rw4Preview" :preview="rw4Preview" />
    <ErzPreviewView v-else-if="erzPreview" :preview="erzPreview" />
    <EcoGamePreviewView v-else-if="ecoGamePreview" :preview="ecoGamePreview" />
    <AudioPreviewView v-else-if="audioPreview" :preview="audioPreview" />
    <VideoPreviewView v-else-if="videoPreview" :preview="videoPreview" />
    <FontPreviewView v-else-if="fontPreview" :preview="fontPreview" />
    <EffectDirectory
      v-else-if="preview?.kind === 'effectDirectory'"
      :key="[preview.packageId, preview.tgi.group, preview.tgi.instance].join('/')"
      :preview="preview"
    />
    <div v-else-if="unsupported" class="preview-empty">
      <FIcon name="FileQuestion" :size="26" aria-label="" />
      <FTypography :header="4" spacing="none">{{
        $t("package.previewUnavailableType", {
          type: props.typeName || $t("package.other"),
        })
      }}</FTypography>
    </div>
    <div v-else class="preview-empty">
      <FTypography :header="4" spacing="none">{{
        $t("package.noPreview")
      }}</FTypography>
    </div>
  </section>
</template>

<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.resource-preview {
  min-height: 300px;
  display: flex;
  flex-direction: column;
  gap: var(--space-lg);
  min-width: 0;
  padding-top: var(--space-lg);
}
.resource-preview.fill-table {
  flex: 1;
  min-height: 0;
}
.fill-table > :deep(.structured-preview) {
  flex: 1;
  min-height: 0;
}
.fill-table > :deep(.structured-preview > .structured-table-wrap) {
  flex: 1;
  max-height: none;
  min-height: 0;
}
.preview-loading {
  display: grid;
  align-content: center;
  justify-items: center;
  gap: var(--space-xl);
  min-height: 300px;
  padding: var(--space-2xl);
}
.preview-error {
  color: var(--danger);
  font-size: var(--text-caption);
  margin: auto;
  padding: var(--space-2xl);
}
.preview-empty {
  align-items: center;
  color: var(--muted-foreground);
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: var(--space-md);
  justify-content: center;
  min-height: 300px;
  padding: var(--space-2xl);
  text-align: center;
}
.preview-empty p {
  font-size: var(--text-caption);
  line-height: 1.5;
  margin: 0;
  max-width: 340px;
}
</style>
