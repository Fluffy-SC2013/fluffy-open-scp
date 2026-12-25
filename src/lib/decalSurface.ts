import type { Camera, Group, Mesh, Object3D, Raycaster, Vector2 } from "three";

type Point = [number, number, number];
export interface DecalSurface {
  point: Point;
  inward: Point;
  basis: number[];
}

export function pickSurface(ray: Raycaster, camera: Camera, pointer: Vector2, world: Group, model: Object3D): DecalSurface | null {
  world.updateWorldMatrix(true, true);
  camera.updateWorldMatrix(true, false);
  ray.setFromCamera(pointer, camera);
  const meshes: Mesh[] = [];
  model.traverseVisible((object) => {
    const mesh = object as Mesh;
    if (mesh.isMesh && mesh.layers.test(camera.layers)) meshes.push(mesh);
  });
  const inverse = world.matrixWorld.clone().invert();
  for (const hit of ray.intersectObjects(meshes, false)) {
    const face = hit.face;
    if (!face) continue;
    const mesh = hit.object as Mesh;
    const material = Array.isArray(mesh.material) ? mesh.material[face.materialIndex] : mesh.material;
    if (!material?.visible) continue;
    const clip = hit.point.clone().project(camera);
    if (clip.z < -1 || clip.z > 1) continue;
    // Use the geometric normal, never the smoothed vertex normals on a curved wall.
    const local = inverse.clone().multiply(mesh.matrixWorld);
    const vertex = (i: number) => mesh.getVertexPosition(i, hit.point.clone()).applyMatrix4(local);
    const a = vertex(face.a);
    const z = vertex(face.b).sub(a).cross(vertex(face.c).sub(a)).normalize();
    const alignment = z.dot(ray.ray.direction.clone().transformDirection(inverse));
    if (!Number.isFinite(alignment) || Math.abs(alignment) < 1e-7) continue;
    if (alignment < 0) z.negate();
    // UVs reverse X in decalBody. Keep Y upright and +Z pointing into the receiver.
    const up = Math.abs(z.z) > 0.9999 ? z.clone().set(0, 1, 0) : z.clone().set(0, 0, 1);
    const x = up.cross(z).normalize();
    const y = z.clone().cross(x).normalize();
    return { point: hit.point.clone().applyMatrix4(inverse).toArray(), inward: z.toArray(),
      basis: [...x.toArray(), ...y.toArray(), ...z.toArray()] };
  }
  return null;
}

export function surfaceOrigin(hit: DecalSurface, scale: number, depth: number, neon: boolean): Point {
  // The body occupies the middle of the projection volume. Give neon 1 cm clearance.
  const half = scale * depth / 2;
  const offset = half + (neon ? Math.min(0.01, half / 2) : 0);
  return hit.point.map((p, i) => p - hit.inward[i] * offset) as Point;
}

// The frozen property editor only exposes groundPointAt. Scope the picker to its live canvas.
type Picker = (x: number, y: number) => DecalSurface | null;
export const surfacePickers = new WeakMap<HTMLCanvasElement, Picker>();
export function surfaceAt(container: HTMLElement, x: number, y: number) {
  for (const canvas of container.querySelectorAll("canvas")) {
    const pick = surfacePickers.get(canvas);
    if (!pick) continue;
    const r = canvas.getBoundingClientRect();
    if (r.width && r.height && x >= r.left && x < r.right && y >= r.top && y < r.bottom)
      return pick(2 * (x - r.left) / r.width - 1, 1 - 2 * (y - r.top) / r.height);
  }
  return null;
}
