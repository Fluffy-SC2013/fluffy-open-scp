import { command, type LotModelPayload } from "@/api/tauri";
import { parseLotModelContainer, parseLotModelObjects } from "@/lib/three-gltf";
import type { Mesh } from "three";
import { rememberRendererLut, releaseRendererLut } from "@/lib/rendererLut";

export async function readLod(project: string, asset: string) {
  const { base64 } = await command<{ base64: string }>("code_flow", {
    request: { project, action: "read-asset", payload: { asset } },
  });
  const binary = atob(base64);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
  const model = parseLotModelContainer(bytes.buffer);
  if (!model.glbs.length) throw new Error("Empty LOTM");
  return model;
}

// Rendering and readback are synchronous. Share one context across a burst of cards.
let renderer: import("three").WebGLRenderer | undefined;
let release: ReturnType<typeof setTimeout> | undefined;

function draw(THREE: typeof import("three"), scene: import("three").Scene, camera: import("three").Camera) {
  clearTimeout(release);
  if (!renderer || renderer.getContext().isContextLost()) {
    renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true });
    renderer.setSize(512, 256);
  }
  release = setTimeout(() => {
    if (renderer) releaseRendererLut(renderer);
    renderer?.dispose();
    renderer?.forceContextLoss();
    renderer = undefined;
  }, 3000);
  renderer.render(scene, camera);
  rememberRendererLut(renderer, scene);
  const image = renderer.domElement.toDataURL();
  renderer.renderLists.dispose();
  return image;
}

// Render a still of the model alone. Keep the scene's runtime materials out of the thumbnail.
export async function lodPreview(payload: LotModelPayload) {
  const THREE = await import("three");
  const objects = await parseLotModelObjects(payload.glbs, payload.upAxis, payload.upAxisDeclared);
  const scene = new THREE.Scene();
  const group = new THREE.Group();
  group.add(...objects);
  let triangles = 0;
  const surface = new THREE.MeshStandardMaterial({ color: 0xb8c9dd, roughness: 0.84, side: THREE.DoubleSide });
  group.traverse(node => {
    const mesh = node as Mesh;
    if (!mesh.isMesh) return;
    triangles += (mesh.geometry.index?.count ?? mesh.geometry.attributes.position.count) / 3;
    for (const material of [mesh.material].flat()) {
      for (const value of Object.values(material)) if (value instanceof THREE.Texture) value.dispose();
      material.dispose();
    }
    mesh.material = surface;
  });
  try {
    const box = new THREE.Box3().setFromObject(group);
    const dimensions = box.getSize(new THREE.Vector3());
    const height = dimensions.z, width = dimensions.x, depth = dimensions.y;
    const size = dimensions.length();
    if (!size || !triangles) throw new Error("Empty geometry");
    group.position.sub(box.getCenter(new THREE.Vector3()));
    scene.add(group, new THREE.HemisphereLight(0xffffff, 0x738194, 1.6));
    const sun = new THREE.DirectionalLight(0xfff7eb, 2.4);
    sun.position.set(-2, -4, 6);
    scene.add(sun);
    const camera = new THREE.OrthographicCamera(-size, size, size / 2, -size / 2, 0.01, size * 6);
    camera.up.set(0, 0, 1);
    camera.position.set(1, -1.5, 0.85).multiplyScalar(size);
    camera.lookAt(0, 0, 0);
    camera.updateMatrixWorld();
    const view = box.translate(box.getCenter(new THREE.Vector3()).negate()).applyMatrix4(camera.matrixWorldInverse);
    const extent = view.getSize(new THREE.Vector3());
    camera.zoom = 0.9 * size / Math.max(extent.x / 2, extent.y);
    camera.updateProjectionMatrix();
    if (!window.WebGL2RenderingContext) return { depth, width, height, triangles, image: "" };
    return { depth, width, height, triangles, image: draw(THREE, scene, camera) };
  } finally {
    group.traverse(node => (node as Mesh).geometry?.dispose());
    surface.dispose();
  }
}
