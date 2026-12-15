// Node 24. Bake the editor's RW4 skins once per shared phase, in native Z-up space.
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { Group, Vector3, AnimationMixer } from "three";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
import { normalizeLotModelScene } from "../../src/lib/three-gltf.ts";
import { selectActorLook } from "../../src/pages/packages/components/preview/actorLook.ts";
import { actorHeadPosition } from "../../src/pages/packages/components/preview/actorHeadAttachment.ts";

const dir = process.argv[2];
const read = (name) =>
  JSON.parse(readFileSync(join(dir, name + ".json"), "utf8"));
const { entries, frames, environment } = read("traffic");
const clips = read("clips");
const loader = new GLTFLoader();
const meshes = [],
  assets = new Map();
async function load(key, part, clip) {
  if (assets.has(key)) return assets.get(key);
  const root = new Group(),
    mixers = [];
  let duration = 0;
  for (const bytes of part.glbs) {
    const { scene, animations } = await loader.parseAsync(
      Uint8Array.from(bytes).buffer,
      "",
    );
    // Remove the GLB display rotation before evaluating both skin and head.
    normalizeLotModelScene(scene, undefined);
    root.add(scene);
    if (clip != null) {
      if (
        animations.length !== part.animationCount ||
        !(animations[clip]?.duration > 0)
      )
        throw Error("incomplete animation export " + key);
      const mixer = new AnimationMixer(scene);
      mixer.clipAction(animations[clip]).play();
      mixers.push(mixer);
      duration = animations[clip].duration;
    }
  }
  const joint = root.getObjectByName("joint" + part.headJoint);
  if (clip != null && !joint) throw Error("missing head joint " + key);
  const phases = [];
  for (let i = 0; i < (duration ? 24 : 1); i++) {
    for (const m of mixers) m.setTime((duration * i) / 24);
    root.updateMatrixWorld(true);
    const vertices = [],
      indices = [],
      v = new Vector3();
    root.traverse((mesh) => {
      if (!mesh.isMesh) return;
      const base = vertices.length,
        geo = mesh.geometry;
      for (let j = 0; j < geo.attributes.position.count; j++)
        vertices.push(
          mesh.getVertexPosition(j, v).applyMatrix4(mesh.matrixWorld).toArray(),
        );
      for (const index of geo.index.array) indices.push(base + index);
    });
    const offset =
      joint && actorHeadPosition(root.matrixWorld, joint.matrixWorld).toArray();
    if (clip != null && !(offset[2] > Math.hypot(offset[0], offset[1])))
      throw Error("head joint is not upright in city Z-up space " + key);
    phases.push([meshes.length, offset]);
    meshes.push([vertices, indices]);
  }
  if (
    duration &&
    (JSON.stringify(phases[0][1]) === JSON.stringify(phases[6][1]) ||
      JSON.stringify(meshes[phases[0][0]][0]) ===
        JSON.stringify(meshes[phases[6][0]][0]))
  )
    throw Error("frozen pose " + key);
  assets.set(key, { phases, duration });
  return assets.get(key);
}
const body = async (i) => assets.get(i) ?? load(i, read("part" + i), clips[i]);
const cars = new Map();
for (const [id, entry] of Object.entries(entries)) {
  const k = entry.models[0]?.tgi;
  if (!k) continue;
  const key = "car" + k.group + "-" + k.instance;
  cars.set(+id, (await load(key, { glbs: read(key) })).phases[0][0]);
}
const samples = [];
let idle = 0,
  walk = 0;
async function resolveRows(pools) {
  const rows = [];
  for (const kind of ["vehicles", "pedestrians"]) {
    for (const [slot, id, x, y, z, vx, vy] of pools[kind]?.points ?? []) {
      const speed = Math.hypot(vx, vy);
      const angle = speed ? Math.atan2(vy, vx) + Math.PI / 2 : 0;
      // A pedestrian handler can reference a standalone mesh (e.g. 63868781).
      // Choose by the resolved graphics resource, not the transaction pool.
      const parts = entries[id].steps.find((s) => s.parts)?.parts;
      if (!parts) {
        if (!cars.has(id)) throw Error("missing vehicle " + id);
        rows.push([slot, id, x, y, z, angle, cars.get(id), null]);
      } else {
        // The sampler does not carry a native appearance seed.
        const look = selectActorLook(
          parts,
          { appearances: [] },
          Math.imul(slot + 1, 0x9e3779b1),
        );
        const moving = speed > 0.1;
        if (moving) walk++;
        else idle++;
        const pose = await body(3 * look.body + Number(moving));
        const head = await body(9 + look.head);
        rows.push([
          slot,
          id,
          x,
          y,
          z,
          angle,
          pose.phases[0][0],
          [head.phases[0][0], pose.duration, pose.phases.map((p) => p[1])],
        ]);
      }
    }
  }
  return rows;
}

// The retail stream polls every 50 ms. Interpolate only nearby samples
// of the same slot and entry. Never bridge a long gap or a teleport.
const draws = [];
// Optional slot for a close-up inspection camera. Leave gaps untracked.
const focusSlot = process.argv[3] == null ? null : Number(process.argv[3]);
let tracked = 0;
function place(rows, seq, lookup = new Map(), start = seq, end = seq + 1) {
  const frame = [];
  let focus = null;
  for (const [slot, id, x, y, z, angle, model, attach] of rows) {
    let px = x,
      py = y,
      pz = z;
    const n = lookup.get(slot);
    if (
      n &&
      n[1] === id &&
      end - start <= 12 &&
      Math.hypot(n[2] - x, n[3] - y, n[4] - z) < (attach ? 5 : 40)
    ) {
      const t = (seq - start) / (end - start);
      px += (n[2] - x) * t;
      py += (n[3] - y) * t;
      pz += (n[4] - z) * t;
    }
    const c = Math.cos(angle),
      s = Math.sin(angle);
    const add = (mesh, [a, b, h]) =>
      frame.push([
        mesh,
        [
          c,
          s,
          0,
          0,
          -s,
          c,
          0,
          0,
          0,
          0,
          1,
          0,
          px + c * a - s * b,
          py + s * a + c * b,
          pz + h,
          1,
        ],
      ]);
    if (attach && slot === focusSlot) {
      focus = [px, py, pz + 0.9];
      tracked++;
    }
    if (attach) {
      const [head, duration, offsets] = attach;
      const phase =
        Math.floor((seq / 20 / duration) * offsets.length) % offsets.length;
      add(model + phase, [0, 0, 0]);
      add(head, offsets[phase]);
    } else add(model, [0, 0, 0]);
  }
  return [focus, frame];
}

if (process.argv[3] === "--live") {
  const { streamTraffic } = await import("./stream_traffic.mjs");
  // Keep the library immutable once the presentation host has received it.
  for (const key of Object.keys(clips)) await body(Number(key));
  for (let i = 9; i < 29; i++) await body(i);
  await streamTraffic(
    process.argv[4],
    environment,
    entries,
    meshes,
    resolveRows,
    (rows, seq) => place(rows, seq)[1],
  );
} else {
  for (const [seq, tick, pools] of frames) {
    samples.push([seq, tick, await resolveRows(pools)]);
  }
  for (let i = 0; i < samples.length; i++) {
    const [start, , rows] = samples[i];
    const [end, , next] = samples[i + 1] ?? [start + 1, 0, []];
    if (!Number.isSafeInteger(start) || end <= start || end - start > 2400)
      throw Error("invalid sequence");
    const lookup = new Map(next.map((row) => [row[0], row]));
    for (let seq = start; seq < end; seq++) {
      draws.push(place(rows, seq, lookup, start, end));
    }
  }
  if (focusSlot != null && !tracked)
    throw Error("pedestrian slot not recorded");
  if (!draws.length) throw Error("empty capture");
  writeFileSync(
    join(dir, "replay.json"),
    JSON.stringify([environment, meshes, draws]),
  );
  console.log({
    meshes: meshes.length,
    samples: samples.length,
    frames: draws.length,
    idle,
    walk,
    tracked,
  });
}
