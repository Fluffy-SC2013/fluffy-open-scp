<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import { useI18n } from "vue-i18n";
import { ThreeViewer } from "@/lib/three-viewer";
import { parseObjModel } from "@/lib/three-obj";
import { parseLotModelContainer } from "@/lib/three-gltf";
import { createSunEnv } from "../property-editor/refinedRender";
import { getPropModelObject } from "../property-editor/propModels";


const props = defineProps<{
  objBase64s: string[];
  texturePngBase64s?: string[];
  textured?: boolean;
  lotModelPayload?: ArrayBuffer | null;
}>();
const { t } = useI18n();
const container = shallowRef<HTMLElement | null>(null);
const error = ref("");
const ready = ref(false);
const lightAzimuth = ref(45);
const lightElevation = ref(55);
const viewer = shallowRef<ThreeViewer | null>(null);

async function rebuild() {
  const instance = viewer.value;
  if (!instance || !props.objBase64s.length) return;
  ready.value = false;
  error.value = "";
  try {
    if (props.textured && props.lotModelPayload) {
      const payload = parseLotModelContainer(props.lotModelPayload);
      const THREE = await import("three");
      const refined = await getPropModelObject(
        THREE,
        payload,
        createSunEnv(THREE),
        0,
      );
      if (!refined) throw new Error("vehicle material model unavailable");
      instance.setModel([refined]);
      instance.setKeyLight(lightAzimuth.value, lightElevation.value);
      ready.value = true;
      return;
    }
    // 多网格（同一模型的多个 MESH 节）并行解析后合并进同一场景
    const objects = await Promise.all(
      props.objBase64s.map((obj, index) => {
        const textures = props.texturePngBase64s ?? [];
        const texture = props.textured ? textures[index] || undefined : undefined;
        return parseObjModel(obj, texture);
      }),
    );
    instance.setModel(objects);
    instance.setKeyLight(lightAzimuth.value, lightElevation.value);
    ready.value = true;
  } catch {
    error.value = t("package.meshLoadFailed");
  }
}
onMounted(async () => {
  const element = container.value;
  if (!element) return;
  try {
    viewer.value = await ThreeViewer.create(element);
    viewer.value.setKeyLight(lightAzimuth.value, lightElevation.value);
    await rebuild();
  } catch {
    error.value = t("package.meshLoadFailed");
  }
});
onBeforeUnmount(() => {
  viewer.value?.dispose();
  viewer.value = null;
});
watch([lightAzimuth, lightElevation], () => {
  viewer.value?.setKeyLight(lightAzimuth.value, lightElevation.value);
});
watch(
  () => [props.objBase64s, props.texturePngBase64s, props.textured, props.lotModelPayload],
  () => void rebuild(),
  { deep: true },
);
</script>

<template>
  <div class="mesh-preview">
    <div class="mesh-controls" role="group" :aria-label="$t('package.lightControls')">
      <label>
        <span>{{ $t("package.lightAzimuth") }}</span>
        <input v-model.number="lightAzimuth" type="range" min="0" max="360" />
      </label>
      <label>
        <span>{{ $t("package.lightElevation") }}</span>
        <input v-model.number="lightElevation" type="range" min="5" max="175" />
      </label>
    </div>
    <div ref="container" class="mesh-viewport" />
    <p v-if="error" class="mesh-error" role="alert">{{ error }}</p>
  </div>
</template>

<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.mesh-preview {
  display: grid;
  gap: var(--space-md);
  min-width: 0;
}
.mesh-controls {
  display: grid;
  gap: var(--space-sm);
}
.mesh-controls label {
  align-items: center;
  display: grid;
  font-size: var(--text-caption);
  grid-template-columns: minmax(0, 1fr) minmax(80px, 160px);
  gap: var(--space-md);
}
.mesh-controls span {
  color: var(--subtle-foreground);
}
.mesh-controls input[type="range"] {
  accent-color: var(--primary);
  width: 100%;
  min-width: 0;
  margin: 0;
}
.mesh-viewport {
  background: var(--surface-elevated);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  cursor: grab;
  aspect-ratio: 16 / 9;
  min-height: 180px;
  max-height: 320px;
  width: 100%;
  min-width: 0;
  overflow: hidden;
  touch-action: none;
}
.mesh-viewport:active {
  cursor: grabbing;
}
.mesh-viewport :deep(canvas) {
  max-width: 100%;
  max-height: 100%;
  display: block;
}
.mesh-error {
  color: var(--danger);
  font-size: var(--text-caption);
  margin: 0;
  padding: 0 var(--space-xl);
}
</style>
