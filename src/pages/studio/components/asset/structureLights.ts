import {
  BufferAttribute,
  BufferGeometry,
  DoubleSide,
  Ray,
  Vector3 as V,
} from "three";
import { MeshBVH } from "three-mesh-bvh";
import type { LightUnit } from "@/api/tauri";

// openscp-asset-plugin/concept/site.json lighting + site_adapter.py:110–138.
// Direction is local +Y in OpenSCP (blend_scene.rs), Blender -Z in the recipe.
const base = {
  outerRadius: 9.3985,
  innerRadius: 1.7688,
  diffuse: 1.6213,
  specular: 0.9599,
  color: [0.9483, 0.8583, 0.7453] as [number, number, number],
};
const fill = { ...base, outerRadius: 7.5, diffuse: base.diffuse * 0.85 };
const down = {
  outerRadius: 5.4624,
  innerRadius: 1.5381,
  diffuse: 5.3182,
  specular: 1,
  color: [0.9862, 0.8955, 0.6838] as [number, number, number],
};
const up = new V(0, 0, 1);
const step = 0.5,
  clearance = 1.4,
  offset = 3.6919,
  height = 3.4313,
  length = 36.6299,
  pitch = 4;
export type LightTask = "add" | "tune";
export interface LightInput {
  triangles: Float32Array;
  size: readonly [number, number];
  center: readonly [number, number];
  lights: LightUnit[];
  task: LightTask;
}
export type LightPatch = Pick<
  LightUnit,
  | "outerRadius"
  | "innerRadius"
  | "diffuse"
  | "specular"
  | "length"
  | "cullDistance"
>;
export interface LightPlan {
  added: LightUnit[];
  changes: { index: number; patch: LightPatch }[];
}
function runs<T>(samples: (T | null)[]) {
  const groups: T[][] = [];
  let current: T[] = [];
  for (const s of samples) {
    if (s === null) current = [];
    else {
      if (!current.length) groups.push(current);
      current.push(s);
    }
  }
  return groups;
}
function position(light: LightUnit) {
  const m = light.transform?.matrix;
  if (!m || m.length !== 12 || !m.every(Number.isFinite)) return;
  const start = new V().fromArray(m, 9);
  const dir = new V().fromArray(m, 3).normalize();
  const len = light.lightType === "Line" ? (light.length ?? 0) : 0;
  return { start, dir, center: start.clone().addScaledVector(dir, len * 0.5) };
}
// Horizontal edges of wall faces only. A triangulated floor diagonal is not a facade.
function frame(t: Float32Array) {
  let longest = 0,
    angle = 0;
  for (let i = 0; i < t.length; i += 9) {
    if (
      Math.max(t[i + 2], t[i + 5], t[i + 8]) -
        Math.min(t[i + 2], t[i + 5], t[i + 8]) <
      0.01
    )
      continue;
    for (let j = 0; j < 9; j += 3) {
      const a = i + j,
        b = i + ((j + 3) % 9);
      if (Math.abs(t[a + 2] - t[b + 2]) >= 0.01) continue;
      const x = t[b] - t[a],
        y = t[b + 1] - t[a + 1],
        span = x * x + y * y;
      if (span > longest) {
        angle = Math.atan2(y, x);
        longest = span;
      }
    }
  }
  return (
    angle - (Math.floor((angle + Math.PI / 4) / (Math.PI / 2)) * Math.PI) / 2
  );
}

function lightMatrix(start: V, direction: V) {
  const y = direction.clone().normalize();
  const x =
    Math.abs(y.z) > 0.999 ? new V(1, 0, 0) : y.clone().cross(up).normalize();
  const z = x.clone().cross(y).normalize();
  return [...x.toArray(), ...y.toArray(), ...z.toArray(), ...start.toArray()];
}

// Existing lamps keep their transforms, type, artistic color and volumetric settings.
// Recompute from recipe baselines each time, never compound previous gains.
function tune(lights: LightUnit[], tree: MeshBVH, angle: number): LightPlan {
  const changes: LightPlan["changes"] = [];
  const entries = lights.flatMap((light) => {
    const pose = position(light);
    if (!pose || !light.lightType) return [];
    const start = pose.start.clone().applyAxisAngle(up, -angle);
    const dir = pose.dir.clone().applyAxisAngle(up, -angle);
    const spot = light.lightType === "Spot",
      line = light.lightType === "Line";
    const profile = spot ? down : line ? base : fill;
    let len = light.length;
    let scale = 1;
    if (spot) {
      const hit = tree.raycastFirst(
        new Ray(start, dir),
        DoubleSide,
        0.05,
        500,
      )?.distance;
      const ground = dir.z < -0.01 && start.z > 0 ? -start.z / dir.z : Infinity;
      const reach = Math.min(hit ?? Infinity, ground);
      len = Number.isFinite(reach)
        ? Math.min(500, Math.max(0.25, reach * 1.1))
        : (len ?? 8.0668);
      scale = Math.min(2, Math.max(0.45, len / 8.0668));
    } else {
      const d = tree.closestPointToPoint(
        pose.center.clone().applyAxisAngle(up, -angle),
      )?.distance;
      if (d != null)
        scale = Math.min(2, Math.max(0.65, d / (line ? offset : 2.8)));
    }
    const center = spot
      ? pose.start.clone().addScaledVector(pose.dir, (len ?? 0) / 1.1)
      : pose.center;
    return [
      {
        light,
        center,
        len,
        scale,
        profile,
        radius: profile.outerRadius * scale,
      },
    ];
  });
  for (const lamp of entries) {
    const { light, center, len, scale, profile, radius } = lamp;
    let overlap = 0;
    for (const other of entries)
      if (other !== lamp) {
        const r = Math.min(radius, other.radius);
        overlap += Math.max(0, 1 - center.distanceTo(other.center) / r);
      }
    const patch: LightPatch = {
      outerRadius: radius,
      innerRadius: profile.innerRadius * scale,
      diffuse: profile.diffuse / (1 + overlap),
      specular: profile.specular,
      length: len,
      cullDistance: "Max",
    };
    if (
      (Object.keys(patch) as (keyof LightPatch)[]).some(
        (k) => patch[k] !== light[k],
      )
    )
      changes.push({ index: light.index, patch });
  }
  return { changes, added: [] };
}

export function planLights(input: LightInput): LightPlan {
  const { triangles, size, center, lights } = input;
  if (
    !triangles.length ||
    triangles.length % 9 ||
    !triangles.every(Number.isFinite)
  )
    throw Error("Invalid mesh");
  const angle = frame(triangles);
  const geo = new BufferGeometry();
  geo.setAttribute("position", new BufferAttribute(triangles.slice(), 3));
  geo.rotateZ(-angle);
  geo.computeBoundingBox();
  const { min: low, max: high } = geo.boundingBox!;
  const extent = high.clone().sub(low);
  if (((extent.x + extent.y) * (1 + extent.z / pitch)) / step > 300000)
    throw Error("Scan too large");
  const tree = new MeshBVH(geo);
  if (input.task === "tune") return tune(lights, tree, angle);
  const cast = (p: V, d: V, max = Infinity) =>
    tree.raycastFirst(new Ray(p, d), DoubleSide, 0, max)?.point;
  const world = (p: V) => p.clone().applyAxisAngle(up, angle);
  const inside = (p: V) =>
    Math.abs(p.x - center[0]) <= size[0] / 2 &&
    Math.abs(p.y - center[1]) <= size[1] / 2;
  const accepted = lights.flatMap((l) => {
    const p = position(l);
    return p ? [p.center] : [];
  });
  const added: LightUnit[] = [];
  let next = lights.reduce((n, l) => Math.max(n, l.index + 1), 0);

  // structure_lights.py:63–96. Validate the entire tube, including its ends.
  function place(a: V, b: V | null, profile: typeof base, spot = false) {
    if (added.length >= 64) return;
    const start = world(a),
      end = b ? world(b) : start;
    if (!inside(start) || !inside(end)) return;
    const delta = b ? b.clone().sub(a) : new V(),
      len = delta.length();
    if (b && (len < 0.1 || cast(a, delta.clone().normalize(), len))) return;
    const mid = start.clone().lerp(end, 0.5);
    if (accepted.some((q) => q.distanceTo(mid) < profile.outerRadius * 0.65))
      return;
    const n = Math.max(1, Math.ceil(len));
    for (let i = 0; i <= n; i++) {
      const d = tree.closestPointToPoint(
        a.clone().addScaledVector(delta, i / n),
      )?.distance;
      if (d == null || d < (spot ? 0.1 : 0.25) || d > profile.outerRadius)
        return;
    }
    const direction = b ? end.clone().sub(start) : new V(0, 0, -1);
    const type = spot ? "Spot" : b ? "Line" : "Point";
    added.push({
      kind: "light",
      index: next++,
      lightType: type,
      transform: { matrix: lightMatrix(start, direction) },
      ...profile,
      color: [...profile.color],
      length: spot ? 8.0668 : b ? len : profile.outerRadius,
      cullDistance: "Max",
      isVolumetric: false,
      volumetricStrength: 0,
      debugName: null,
      fields: [],
    });
    accepted.push(mid);
  }
  // structure_lights.py:20–46,98–185. All samples in the dominant wall frame.
  for (const axis of ["x", "y"] as const)
    for (const sign of [-1, 1]) {
      const across = axis === "x" ? "y" : "x";
      const inward = new V();
      inward[axis] = -sign;
      function skin(z: number) {
        const origin = low.clone();
        origin.z = z;
        origin[axis] = (sign > 0 ? high : low)[axis] + sign;
        const samples: (V | null)[] = [];
        for (let i = 0; i < Math.ceil(extent[across] / step); i++) {
          origin[across] = low[across] + (i + 0.5) * step;
          samples.push(cast(origin, inward) ?? null);
        }
        return samples;
      }
      if (extent.z > height) {
        const covered: ({ probe: V; roof: V } | null)[] = [];
        for (const hit of skin(low.z + height)) {
          let candidate = null;
          if (hit)
            for (const scale of [1, 0.65, 0.4]) {
              const probe = hit
                .clone()
                .addScaledVector(inward, -offset * scale);
              const roof = cast(probe, up, base.outerRadius);
              if (roof) {
                candidate = { probe, roof };
                break;
              }
            }
          const previous = covered.at(-1);
          if (
            previous &&
            candidate &&
            Math.abs(previous.probe[axis] - candidate.probe[axis]) > 0.45
          )
            covered.push(null);
          covered.push(candidate);
        }
        const margin = Math.ceil(clearance / step);
        for (const row of runs(covered)) {
          if (row.length < 2 * margin + 7) continue;
          const depths = row.map((q) => q.probe[axis]);
          if (
            depths.reduce((a, b) => Math.max(a, b)) -
              depths.reduce((a, b) => Math.min(a, b)) >
            1
          )
            continue;
          const group = row.slice(margin, -margin);
          // LOTM has no Blender part tags. Infer short, level entrance canopies from underside hits.
          const roof = row.map((q) => q.roof.z);
          if (
            row.length * step <= 16 &&
            Math.max(...roof) - Math.min(...roof) < 0.3 &&
            roof[0] - low.z <= 8
          ) {
            const mid = Math.floor(group.length / 2);
            for (const d of group.length >= 14 ? [-6, 6] : [0]) {
              const p = group[mid + d].roof.clone();
              p.z -= 0.15;
              if (!cast(p, new V(0, 0, -1), height - 0.2))
                place(p, null, down, true);
            }
            continue;
          }
          const last = group.length - 1,
            count = Math.ceil((last * step) / length);
          for (let i = 0; i < count; i++)
            place(
              group[Math.floor((i * last) / count)].probe,
              group[Math.floor(((i + 1) * last) / count)].probe,
              base,
            );
        }
      }
      const stacks: { level: number; first: V; last: V }[] = [];
      for (let i = 0; i < Math.ceil(extent.z / pitch); i++) {
        const z = low.z + (i + 0.5) * pitch;
        if (z >= high.z) break;
        for (const row of runs(skin(z))) {
          const depths = row.map((p) => p.dot(inward)),
            span = 30 / step;
          const recessed = row.map((p, j) => {
            const l = Math.min(...depths.slice(Math.max(0, j - span), j + 1)),
              r = Math.min(...depths.slice(j, j + span + 1));
            return depths[j] - Math.max(l, r) >= 1.5 ? p : null;
          });
          for (const band of runs(recessed)) {
            if (band.length * step < 2) continue;
            const point = band[Math.floor(band.length / 2)]
              .clone()
              .addScaledVector(inward, -2.8);
            const stack = stacks.find(
              (s) =>
                s.level === i - 1 &&
                Math.hypot(s.last.x - point.x, s.last.y - point.y) < 1,
            );
            if (stack) {
              stack.level = i;
              stack.last = point;
            } else stacks.push({ level: i, first: point, last: point });
          }
        }
      }
      for (const { first, last } of stacks) {
        if (
          last.z <= low.z + base.outerRadius &&
          cast(first, up, base.outerRadius)
        )
          continue;
        place(first, first === last ? null : last, fill);
      }
    }
  return { added, changes: [] };
}
