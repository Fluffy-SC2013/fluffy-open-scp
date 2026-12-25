import * as THREE from "three";
import { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";
import type { EffectDefinitionData } from "@/api/tauri";
import { createParticleEffect, type ParticleEffectView } from "../property-editor-next/effects";

export function createEffectStage(canvas: HTMLCanvasElement) {
  const renderer = new THREE.WebGLRenderer({ canvas, alpha: true });
  renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 1.5));
  const scene = new THREE.Scene();
  const camera = new THREE.PerspectiveCamera(42, 1, 0.001, 10000);
  camera.up.set(0, 0, 1);
  camera.position.set(0, -3, 1);
  const controls = new OrbitControls(camera, canvas);
  let view: ParticleEffectView | undefined;
  let paused = false;
  let visible = false;
  let framed = false;
  let last = 0;
  let frame = 0;

  // The picking proxy and unused vertices do not describe the live particle bounds.
  function fit() {
    if (!view) return;
    const bounds = new THREE.Box3();
    const point = new THREE.Vector3();
    view.object.updateMatrixWorld(true);
    for (const mesh of view.object.children) {
      if (!(mesh instanceof THREE.Mesh) || mesh.userData.pickOnly) continue;
      const geometry = mesh.geometry as THREE.BufferGeometry;
      const positions = geometry.getAttribute("position");
      const sizes = geometry.getAttribute("aSize");
      for (let i = 0; i < geometry.drawRange.count / 6; i++) {
        point.fromBufferAttribute(positions, i * 4).applyMatrix4(mesh.matrixWorld);
        const radius = sizes.getX(i * 4) * 0.6;
        bounds.expandByPoint(point.addScalar(-radius));
        bounds.expandByPoint(point.addScalar(2 * radius));
      }
    }
    if (bounds.isEmpty()) return;
    const radius = Math.max(0.001, bounds.getSize(point).length() / 2);
    const distance = radius * 3.2 / Math.min(1, camera.aspect);
    if (!Number.isFinite(distance)) return;
    bounds.getCenter(controls.target);
    camera.position.set(0.35, -1, 0.38).normalize().multiplyScalar(distance).add(controls.target);
    camera.near = distance / 1000;
    camera.far = distance * 100;
    camera.updateProjectionMatrix();
    controls.update();
    framed = true;
  }

  function draw() {
    if (view && visible) renderer.render(scene, camera);
  }
  function animate(now: number) {
    if (!view || !visible || paused) return;
    frame = requestAnimationFrame(animate);
    if (now - last < 30) return;
    view.tick(Math.min(0.1, (now - last) / 1000));
    last = now;
    if (!framed) fit();
    draw();
  }
  function sync() {
    cancelAnimationFrame(frame);
    last = performance.now();
    if (visible && view && !paused) frame = requestAnimationFrame(animate);
    draw();
  }
  const resize = new ResizeObserver(() => {
    const { clientWidth: width, clientHeight: height } = canvas;
    if (!width || !height) return;
    renderer.setSize(width, height, false);
    camera.aspect = width / height;
    camera.updateProjectionMatrix();
    draw();
  });
  resize.observe(canvas);
  const intersection = new IntersectionObserver(([entry]) => {
    visible = entry.isIntersecting;
    sync();
  });
  intersection.observe(canvas);
  controls.addEventListener("change", draw);

  function clear() {
    cancelAnimationFrame(frame);
    if (!view) return;
    scene.remove(view.object);
    view.dispose();
    view = undefined;
    renderer.clear();
  }
  return {
    clear,
    pause(value: boolean) {
      paused = value;
      sync();
    },
    show(effect: EffectDefinitionData) {
      clear();
      view = createParticleEffect(THREE, {
        kind: "effect", index: effect.effectId, transform: null,
        effectId: null, externalId: null, enabled: true, fields: [],
      }, effect.emitters, 2048);
      scene.add(view.object);
      framed = false;
      paused = false;
      for (let i = 0; i < 8; i++) view.tick(0.1);
      sync();
    },
    dispose() {
      clear();
      intersection.disconnect();
      resize.disconnect();
      controls.removeEventListener("change", draw);
      controls.dispose();
      renderer.dispose();
      renderer.forceContextLoss();
    },
  };
}
