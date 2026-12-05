<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import MapViewer3D from "./MapViewer3D.vue";
import MapResourceControls from "./MapResourceControls.vue";
import FSheet from "@/components/ui/FSheet.vue";
import FButton from "@/components/ui/FButton.vue";
import { Switch } from "@/components/ui/switch";
import FIcon from "@/components/extensions/FIcon.vue";
import FEmpty from "@/components/extensions/FEmpty.vue";
import type { Region3DData } from "@/lib/region-map";
import { hasStateResource } from "./map-state-fields";
const props = defineProps<{
  data: Region3DData | null;
  title?: string;
  emptyHint?: string;
  selectedPlotUid?: string | null;
  options?: { kind: string; label: string; available: boolean }[];
  resourceEditor?: {
    data?: Region3DData;
    editing: boolean;
    radius: number;
    pointPlacement?: boolean;
  };
}>();
const emit = defineEmits<{
  selectPlot: [uid: string];
  resourceStroke: [points: [number, number][]];
}>();
const activeResource = defineModel<string | null>("activeResource", {
  default: null,
});
const { t } = useI18n();
function stamp(x: number, y: number) {
  if (props.resourceEditor?.editing && props.resourceEditor.pointPlacement)
    emit("resourceStroke", [[x, y]]);
}
const fullscreen = ref(false),
  opacity = ref(0.75);
const plots = ref(true),
  vegetation = ref(true),
  water = ref(true),
  roads = ref(true);
const layers = computed(() => ({
  showPlots: plots.value,
  selectedPlotUid: props.selectedPlotUid,
  showVegetation: vegetation.value,
  showWater: water.value,
  showRoads: roads.value,
  activeResource: activeResource.value,
  resourceOpacity: opacity.value,
  resourceData: props.resourceEditor?.data,
  resourceBrushDrag:
    !!props.resourceEditor && !props.resourceEditor.pointPlacement,
  terrainEditing: props.resourceEditor?.editing ?? false,
  brushRadius: props.resourceEditor?.radius ?? 256,
}));
const options = computed(() =>
  (
    props.options ??
    ["soil", "waterTable", "cityWaterTable", "forest"].map((kind) => ({
      kind,
      available:
        kind !== "cityWaterTable" || hasStateResource(props.data, kind),
      label: t(`studio.map.res${kind[0]!.toUpperCase() + kind.slice(1)}`),
    }))
  ).filter(
    (option) =>
      !["desirability", "desirabilitytwo"].includes(option.kind.toLowerCase()),
  ),
);
watch(options, () => {
  if (
    !options.value.some(
      (option) => option.kind === activeResource.value && option.available,
    )
  )
    activeResource.value = null;
});
</script>
<template>
  <section class="map-preview-pane nodrag nopan nowheel">
    <header v-if="data" class="viewport-bar">
      <strong class="region-title">{{ title || t("studio.map.title") }}</strong>
      <MapResourceControls
        v-model="activeResource"
        v-model:opacity="opacity"
        :options="options"
        :disabled="!data"
      />
      <FButton
        class="viewport-action"
        variant="secondary"
        size="sm"
        :aria-label="t('studio.map.fullscreen')"
        @click="fullscreen = true"
      >
        <FIcon name="Expand" :size="15" />
      </FButton>
      <slot name="actions" />
    </header>
    <div class="viewport" :class="{ 'viewport-empty': !data }">
      <MapViewer3D
        v-if="data && !fullscreen"
        :data="data"
        v-bind="layers"
        @select-plot="emit('selectPlot', $event)"
        @terrain-point="stamp"
        @resource-stroke="emit('resourceStroke', $event)"
      />
      <FEmpty
        v-if="!data"
        class="empty"
        icon-name="Map"
        variant="compact"
        :title="t('studio.map.emptyTitle')"
        :desc="emptyHint ?? t('studio.map.emptyDescription')"
      />
    </div>
    <FSheet v-model:open="fullscreen" width="100vw">
      <section class="fullscreen">
        <header class="viewport-bar">
          <strong class="region-title">{{
            title || t("studio.map.title")
          }}</strong
          ><MapResourceControls
            v-model="activeResource"
            v-model:opacity="opacity"
            :options="options"
            :disabled="!data"
          /><FButton
            class="viewport-action"
            variant="secondary"
            size="sm"
            :aria-label="t('shell.close')"
            @click="fullscreen = false"
          >
            <FIcon name="X" :size="15" />
          </FButton>
        </header>
        <div class="viewport">
          <MapViewer3D
            v-if="fullscreen"
            :data="data"
            v-bind="layers"
            @select-plot="emit('selectPlot', $event)"
            @terrain-point="stamp"
            @resource-stroke="emit('resourceStroke', $event)"
          />
        </div>
      </section>
    </FSheet>
    <Teleport to="body" :disabled="!fullscreen">
      <aside v-if="data" :class="['layers', { floating: fullscreen }]">
        <label
          ><Switch v-model="plots" :aria-label="t('studio.map.layerPlots')" />{{
            t("studio.map.layerPlots")
          }}</label
        >
        <label
          ><Switch
            v-model="vegetation"
            :aria-label="t('studio.map.layerVegetation')"
          />{{ t("studio.map.layerVegetation") }}</label
        >
        <label
          ><Switch v-model="water" :aria-label="t('studio.map.layerWater')" />{{
            t("studio.map.layerWater")
          }}</label
        >
        <label
          ><Switch v-model="roads" :aria-label="t('studio.map.layerRoads')" />{{
            t("studio.map.layerRoads")
          }}</label
        >
        <span class="camera-hint">{{ t("studio.map.cameraHint") }}</span>
      </aside>
    </Teleport>
  </section>
</template>
<style scoped>
.map-preview-pane {
  display: flex;
  flex-direction: column;
  min-height: 0;
  height: 100%;
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  background: var(--surface);
  overflow: hidden;
}
.viewport-bar {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-md) var(--space-lg);
  justify-content: flex-end;
  align-items: center;
  padding: var(--space-md) var(--space-lg);
  border-bottom: 1px solid var(--border);
  background: var(--surface);
}
.region-title {
  font-size: var(--text-body);
  overflow-wrap: anywhere;
  margin-inline-end: auto;
}
.viewport-action {
  min-width: 28px;
  min-height: 28px;
  padding: 0;
  border-radius: var(--radius-sm);
}
.viewport {
  position: relative;
  flex: 1;
  min-height: 0;
}
.viewport :deep(.viewer3d) {
  min-height: 0;
}
.viewport-empty {
  background-color: var(--surface);
  background-image:
    linear-gradient(
      to right,
      color-mix(in srgb, var(--brand) 12%, transparent) 1px,
      transparent 1px
    ),
    linear-gradient(
      to bottom,
      color-mix(in srgb, var(--brand) 12%, transparent) 1px,
      transparent 1px
    );
  background-size: 32px 32px;
  background-position: center;
}
.empty {
  position: absolute;
  inset-block-start: 50%;
  inset-inline-start: 50%;
  translate: -50% -50%;
  inline-size: min(25rem, calc(100% - 2rem));
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  background: var(--surface);
  box-shadow: var(--shadow-md);
}
.fullscreen {
  height: 100vh;
  display: flex;
  flex-direction: column;
  background: var(--surface);
  color: var(--foreground);
}
.layers {
  display: flex;
  align-items: center;
  gap: var(--space-lg);
  flex-wrap: wrap;
  padding: var(--space-md);
  background: var(--surface);
  color: var(--foreground);
  border-top: 1px solid var(--border);
  font-size: var(--text-caption);
}
.camera-hint {
  margin-inline-start: auto;
  color: var(--muted-foreground);
}
.layers label {
  display: flex;
  align-items: center;
  gap: var(--space-sm);
}
.layers.floating {
  position: fixed;
  z-index: 200;
  right: 24px;
  top: 110px;
  display: grid;
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
}
.layers.floating .camera-hint {
  display: none;
}
</style>
