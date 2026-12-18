import { command, type LotModelPayload } from "@/api/tauri";
import { parseLotModelContainer, parseLotModelObjects } from "@/lib/three-gltf";
import type { Mesh } from "three";

export async function readLod(project: string, asset: string) {
  const { base64 } = await command<{ base64: string }>("code_flow", {
    request: { project, action: "read-asset", payload: { asset } },
  });
  const bytes = Uint8Array.from(atob(base64), c => c.charCodeAt(0));
  const model = parseLotModelContainer(bytes.buffer);
  if (!model.glbs.length) throw new Error("Empty LOTM");
  return model;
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
  let renderer: InstanceType<typeof THREE.WebGLRenderer> | undefined;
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
    renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true });
    renderer.setSize(512, 256);
    renderer.render(scene, camera);
    return { depth, width, height, triangles, image: renderer.domElement.toDataURL() };
  } finally {
    group.traverse(node => (node as Mesh).geometry?.dispose());
    surface.dispose();
    renderer?.dispose();
    renderer?.forceContextLoss();
  }
}
