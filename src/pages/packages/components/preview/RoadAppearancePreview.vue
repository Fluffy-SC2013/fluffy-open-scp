<script setup lang="ts">
import { ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import * as THREE from "three";
import { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";
import { command, type Tgi } from "@/api/tauri";
import {
  createRoadAppearanceScene,
  disposeRoadAppearance,
  type RoadAppearance,
} from "./roadAppearanceScene";

const props = defineProps<{
  packageId?: number;
  tgi?: Tgi;
  loadRecipe?: () => Promise<[number, RoadAppearance]>;
}>();
const { t } = useI18n();
const host = ref<HTMLDivElement | null>(null);
const status = ref<"loading" | "empty" | "error" | "ready">("loading");
const unresolved = ref(0);
const groundDepth = ref(0);

watch(
  () => [host.value, props.packageId, props.tgi, props.loadRecipe] as const,
  async ([element, packageId, tgi, loadRecipe], _, onCleanup) => {
    if (!element) return;
    status.value = "loading";
    unresolved.value = 0;
    groundDepth.value = 0;
    let cancelled = false;
    let release: (() => void) | undefined;
    onCleanup(() => {
      cancelled = true;
      release?.();
    });
    try {
      if (!loadRecipe && (packageId === undefined || !tgi)) {
        status.value = "error";
        return;
      }
      const [instance, assets] = loadRecipe
        ? await loadRecipe()
        : ([
            tgi?.instance ?? 0,
            await command<RoadAppearance>("read_road_appearance", {
              packageId,
              tgi,
            }),
          ] as const);
      if (cancelled) return;
      const road = await createRoadAppearanceScene(
        assets,
        instance,
        loadRecipe ? "straight" : "curve",
      );
      if (cancelled) {
        disposeRoadAppearance(road);
        return;
      }
      release = () => disposeRoadAppearance(road);
      groundDepth.value = Math.max(
        0,
        -Number(road.userData.previewGroundHeight ?? 0),
      );
      const bounds = new THREE.Box3().setFromObject(road);
      if (bounds.isEmpty()) {
        release();
        release = undefined;
        status.value = "empty";
        return;
      }

      const renderer = new THREE.WebGLRenderer({
        antialias: true,
        alpha: true,
      });
      release = () => {
        renderer.dispose();
        renderer.forceContextLoss();
        disposeRoadAppearance(road);
      };
      renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
      const scene = new THREE.Scene();
      const daylight = new THREE.DirectionalLight(0xffffff, 2.1);
      daylight.position.set(-40, 80, 50);
      scene.add(
        road,
        daylight,
        new THREE.HemisphereLight(0xeaf1ff, 0x526377, 1.5),
      );
      const camera = new THREE.PerspectiveCamera(42, 1, 0.1, 2000);
      const center = bounds.getCenter(new THREE.Vector3());
      const span = bounds.getSize(new THREE.Vector3()).length();
      const controls = new OrbitControls(camera, renderer.domElement);
      controls.target.copy(center);
      controls.maxDistance = span * 4;
      const draw = () => renderer.render(scene, camera);
      const resize = () => {
        if (!element.clientWidth || !element.clientHeight) return;
        renderer.setSize(element.clientWidth, element.clientHeight, false);
        camera.aspect = element.clientWidth / element.clientHeight;
        camera.updateProjectionMatrix();
        draw();
      };
      const observer = new ResizeObserver(resize);
      const releaseRenderer = release;
      release = () => {
        observer.disconnect();
        controls.removeEventListener("change", draw);
        controls.dispose();
        renderer.domElement.remove();
        releaseRenderer();
      };
      element.appendChild(renderer.domElement);
      observer.observe(element);
      camera.position
        .copy(center)
        .addScaledVector(new THREE.Vector3(0.6, 0.9, 1), span);
      controls.update();
      resize();
      controls.addEventListener("change", draw);
      unresolved.value = new Set(assets.unsupportedComponents).size;
      status.value = "ready";
    } catch {
      release?.();
      release = undefined;
      if (!cancelled) status.value = "error";
    }
  },
  { immediate: true, flush: "post" },
);
</script>

<template>
  <section
    class="road-appearance"
    :class="{ embedded: loadRecipe }"
    :aria-label="t('roadAsset.appearance.view3d')"
  >
    <div ref="host" class="viewport" />
    <p v-if="status !== 'ready'" class="status" role="status">
      {{ t(`roadAsset.appearance.${status}`) }}
    </p>
    <p v-if="status === 'ready' && groundDepth > 0" class="sample-ground">
      {{
        t("roadAsset.appearance.supportGround", {
          depth: groundDepth.toFixed(1),
        })
      }}
    </p>
    <p v-if="status === 'ready' && unresolved" class="status">
      {{ t("roadAsset.appearance.partial", { count: unresolved }) }}
    </p>
  </section>
</template>

<style scoped>
/* Hallmark 路 genre: modern-minimal 路 macrostructure: Workbench 路 design-system: design.md 路 designed-as-app */
.road-appearance {
  position: relative;
  min-block-size: 260px;
  flex: 1;
  border: 1px solid var(--border);
  border-radius: 6px;
  overflow: hidden;
  background: var(--surface-elevated);
}
.embedded {
  position: absolute;
  inset: 0;
  min-block-size: 0;
  border: 0;
  border-radius: 0;
}
.viewport {
  position: absolute;
  inset: 0;
}
.viewport :deep(canvas) {
  width: 100%;
  height: 100%;
  display: block;
}
.status {
  position: absolute;
  inset-inline: 10px;
  inset-block-start: 8px;
  margin: 0;
  color: var(--muted-foreground);
  font-size: var(--text-caption);
  pointer-events: none;
}
.sample-ground {
  position: absolute;
  inset-inline: 10px;
  inset-block-end: 8px;
  margin: 0;
  font-size: var(--text-caption);
  line-height: 1.5;
  color: var(--muted-foreground);
  background: var(--surface-elevated);
  border-radius: var(--radius-sm);
  padding: 3px var(--space-sm);
  pointer-events: none;
}
</style>
