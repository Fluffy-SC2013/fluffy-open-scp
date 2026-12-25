<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, shallowRef, watch } from "vue";
import { useI18n } from "vue-i18n";
import { isTauri } from "@/api";
import { loadLotPreviewSession } from "./lotPreviewSession";
import type { LotEditorSession } from "@/api/tauri";
import { useEditorPackageContext } from "@/composables/useEditorPackages";
import type { RasterSource, RasterSchema } from "@/lib/raster-editor/schema";
import PropertyEditorViewport from "@/pages/packages/components/property-editor/PropertyEditorViewport.vue";
const props = defineProps<{
  raw: string;
  png: string;
  width: number;
  height: number;
  metersPerPixel: number;
  colors: [number, number, number, number][];
  target: RasterSource | null;
  material?: RasterSchema["lot"];
  texture: boolean;
  eager?: boolean;
  renderMode?: "default" | "refined";
  albedoPng?: string | null;
}>();
const renderMode = props.renderMode ?? "default";
const { t } = useI18n();
const packages = useEditorPackageContext();
const session = shallowRef<Partial<LotEditorSession> | null>(null);
const bound = shallowRef<LotEditorSession | null>(null);
const error = shallowRef("");
const loading = shallowRef(false);
const root = shallowRef<HTMLElement | null>(null);
const visible = shallowRef(props.eager || typeof IntersectionObserver === "undefined");
let visibilityObserver: IntersectionObserver | null = null;
onMounted(() => {
  if (props.eager || !root.value || typeof IntersectionObserver === "undefined") return;
  // 预览会在面板和全屏之间移动，视口根仍会考虑滚动容器的裁剪。
  visibilityObserver = new IntersectionObserver(([entry]) => {
    visible.value = entry.isIntersecting;
  }, { threshold: 0.01 });
  visibilityObserver.observe(root.value);
});
let generation = 0;
let loadedKey = "";
onBeforeUnmount(() => {
  generation++;
  visibilityObserver?.disconnect();
});
watch(
  () =>
    [visible.value, props.target, packages.opened.map((p) => p.package.packageId)] as const,
  async () => {
    const epoch = ++generation;
    if (!visible.value) {
      loading.value = false;
      return;
    }
    const key = JSON.stringify([props.target, packages.opened.map((p) => p.package.packageId)]);
    if (key === loadedKey) return;
    session.value = null;
    bound.value = null;
    error.value = "";
    loading.value = false;
    if (!isTauri()) return;
    loading.value = true;
    try {
      const value = await loadLotPreviewSession(
        props.target,
        packages.opened.map((p) => p.package.packageId),
        () => epoch !== generation,
      );
      if (epoch === generation) {
        session.value = value.atlas;
        bound.value = value.bound;
        loadedKey = key;
      }
    } catch (e) {
      if (epoch === generation) error.value = String(e);
    } finally {
      if (epoch === generation) loading.value = false;
    }
  },
  { immediate: true, deep: true },
);
const pngUrl = (value?: string | null) =>
  value ? `data:image/png;base64,${value}` : null;
const grouping = {
  lights: [],
  decals: [],
  props: [],
  effects: [],
  spawners: [],
  pathPoints: [],
};
const emptyMap = new Map();
const emptySet = new Set<string>();
const treeIds = new Set<number>();
const edgePreviewKey = computed(() => JSON.stringify([
  props.material?.borderWidths,
  props.material?.colorHeights,
  props.material?.borderHeights,
]));
</script>
<template>
  <div ref="root" class="lot-preview">
    <p v-if="loading" role="status">{{ t("rasterEditor.loadingPreview") }}</p>
    <p v-else-if="error" role="alert">
      {{ t("rasterEditor.previewError") }} {{ error }}
    </p>
    <p v-else-if="!session?.lotSurfacePng && !albedoPng" role="status">
      {{ t("rasterEditor.missingAtlas") }}
    </p>
    <PropertyEditorViewport
      :key="edgePreviewKey"
      v-if="visible && (session?.lotSurfacePng || albedoPng || (eager && !texture && !loading && png))"
      ground-only
      :model-payload="null"
      :model-lods="[]"
      :active-lod="0"
      :render-mode="renderMode"
      :grouping="grouping"
      :lot-size="
        material?.size ?? (texture ? session?.lotSize : bound?.lotSize) ?? [
          width * metersPerPixel,
          height * metersPerPixel,
        ]
      "
      :lot-tile-period="material?.tilePeriod ?? bound?.lotTilePeriod ?? [8, 8]"
      :lot-placement="null"
      :lot-colors="colors"
      :lot-colors-authored="[true, true, true, true]"
      :lot-border-colors="material?.borderColors ?? bound?.lotBorderColors ?? []"
      :lot-border-widths="material?.borderWidths ?? bound?.lotBorderWidths ?? [0, 0, 0, 0]"
      :lot-border-pattern-indices="
        material?.borderPatternIndices ?? bound?.lotBorderPatternIndices ?? [0, 0, 0, 0]
      "
      :lot-color-heights="material?.colorHeights ?? bound?.lotColorHeights"
      :lot-border-heights="material?.borderHeights ?? bound?.lotBorderHeights"
      :lot-base-tile="material?.baseTile ?? bound?.lotBaseTile ?? 8"
      :lot-overlay-box-offset="null"
      :lot-model-bbox-center="null"
      :lot-mask-png="texture ? pngUrl(session?.lotMaskPng) : png"
      :lot-mask-raw-rgba="texture ? (session?.lotMaskRawRgba ?? null) : raw"
      :lot-albedo-png="albedoPng ?? pngUrl(session?.lotAlbedoPng)"
      :lot-surface-png="texture ? png : pngUrl(session?.lotSurfacePng)"
      :lot-normal-atlas-png="pngUrl(session?.lotNormalAtlasPng)"
      :prop-models="emptyMap"
      :prop-tree-ids="treeIds"
      :tree-model-payloads="[]"
      :tree-atlas-png="null"
      :decal-textures="[]"
      :selected-id="null"
      :hidden-units="emptySet"
      :group-visibility="{ lot: true, dimensions: false }"
      model-state="missing"
    />
  </div>
</template>
<style scoped>
.lot-preview {
  height: 100%;
  display: flex;
  flex-direction: column;
  min-height: 0;
}
.lot-preview :deep(.viewport-pane) {
  flex: 1;
  min-height: 0;
}
p {
  font-size: var(--text-caption);
  color: var(--muted-foreground);
  margin: 4px 0;
}
</style>
