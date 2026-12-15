// Pair complete, flushed capture records. Never use an index from another process.
import { open, readFile } from "node:fs/promises";
import { once } from "node:events";
import { setTimeout as sleep } from "node:timers/promises";

export function remap(catalog, environment, entries) {
  if (catalog.index_verified !== true || catalog.environment !== environment)
    throw Error("unverified or foreign transport catalog");
  const ids = new Map();
  for (const [index, entry] of Object.entries(entries)) {
    const { group, instance } = entry.steps[0].tgi;
    ids.set(group + ":" + instance, Number(index));
  }
  return catalog.entries.map(
    ({ graphics: g }) => g && ids.get(g[1] + ":" + g[0]),
  );
}

async function send(b) {
  if (!process.stdout.write(b)) await once(process.stdout, "drain");
}
function jsonFrame(value) {
  const data = Buffer.from(JSON.stringify(value));
  const len = Buffer.alloc(4);
  len.writeUInt32LE(data.length);
  return Buffer.concat([len, data]);
}

export async function streamTraffic(
  stem,
  environment,
  entries,
  meshes,
  resolve,
  place,
) {
  const catalog = JSON.parse(await readFile(stem + ".entries.json", "utf8"));
  const mapping = remap(catalog, environment, entries);
  const packets = await open(stem + ".scp", "r");
  const metrics = await open(stem + ".graphics.jsonl", "r");
  let pending = "",
    rows = [],
    seq = 0,
    last = Date.now(),
    missing = 0,
    total = 0;
  const chunk = Buffer.alloc(65536);
  async function exact(length) {
    const b = Buffer.alloc(length);
    for (let n = 0; n < length;) {
      const { bytesRead } = await packets.read(b, n, length - n);
      if (!bytesRead) {
        if (Date.now() - last > 5000) throw Error("incomplete camera packet");
        await sleep(10);
      }
      n += bytesRead;
    }
    return b;
  }
  try {
    await send(jsonFrame([environment, meshes]));
    while (true) {
      let split = pending.indexOf("\n");
      if (split < 0) {
        const { bytesRead } = await metrics.read(chunk, 0, chunk.length);
        if (!bytesRead) {
          if (Date.now() - last > 5000) {
            if (pending || !seq)
              throw Error("missing or incomplete graphics record");
            break;
          }
          await sleep(10);
        }
        pending += chunk.toString("utf8", 0, bytesRead);
        if (pending.length > 1048576) throw Error("graphics record too large");
        continue;
      }
      const record = JSON.parse(pending.slice(0, split));
      pending = pending.slice(split + 1);
      const head = await exact(37);
      const edits = head.readUInt32LE(32);
      if (
        head.toString("ascii", 0, 4) !== "SCP1" ||
        edits > 8192 ||
        head[36] > 1 ||
        head.readUInt32LE(4) !== environment ||
        head.readBigUInt64LE(8) !== BigInt(catalog.base_tick) ||
        head.readBigUInt64LE(16) !== BigInt(seq) ||
        record.sequence !== seq ||
        head.readBigUInt64LE(24) !== BigInt(record.tick)
      )
        throw Error("capture mismatch at " + seq);
      const body = await exact(84 * edits + 64 * head[36]);
      if (record.transport) {
        const mapped = {};
        for (const kind of ["vehicles", "pedestrians"]) {
          const points = [];
          for (const [slot, id, ...point] of record.transport[kind]?.points ??
            []) {
            const key = mapping[id];
            if (key == null) {
              missing++;
              continue;
            }
            points.push([slot, key, ...point]);
          }
          mapped[kind] = { points };
        }
        rows = await resolve(mapped);
      }
      const frame = place(rows, seq);
      total += frame.length;
      await send(
        Buffer.concat([head, body, jsonFrame([seq, record.tick, frame])]),
      );
      seq++;
      last = Date.now();
    }
    console.error({ packets: seq, placements: total, unmapped: missing });
  } finally {
    await packets.close();
    await metrics.close();
  }
}
