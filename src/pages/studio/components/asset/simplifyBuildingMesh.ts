import { MeshoptSimplifier as simplifier } from "meshoptimizer";

interface Accessor {
  bufferView: number;
  count: number;
  type: "VEC2" | "VEC3" | "VEC4" | "SCALAR";
  componentType: number;
  byteOffset?: number;
  sparse?: unknown;
  min?: number[];
  max?: number[];
}
interface Document {
  buffers: { byteLength: number }[];
  bufferViews: {
    buffer: number;
    byteOffset?: number;
    byteLength: number;
    byteStride?: number;
  }[];
  accessors: Accessor[];
  meshes: {
    primitives: {
      attributes: Record<string, number>;
      indices: number;
      mode?: number;
      targets?: unknown;
    }[];
  }[];
}

function encode(doc: Document, streams: Uint8Array[]) {
  let size = 0;
  for (const [i, stream] of streams.entries()) {
    doc.bufferViews[i].byteOffset = size;
    doc.bufferViews[i].byteLength = stream.byteLength;
    size += (stream.byteLength + 3) & ~3;
  }
  doc.buffers[0].byteLength = size;
  const json = new TextEncoder().encode(JSON.stringify(doc));
  const length = (json.length + 3) & ~3;
  const bytes = new Uint8Array(28 + length + size);
  new Uint32Array(bytes.buffer, 0, 5).set([
    0x46546c67,
    2,
    bytes.length,
    length,
    0x4e4f534a,
  ]);
  bytes.fill(32, 20, 20 + length);
  bytes.set(json, 20);
  new Uint32Array(bytes.buffer, 20 + length, 2).set([size, 0x004e4942]);
  streams.forEach((s, i) =>
    bytes.set(s, 28 + length + doc.bufferViews[i].byteOffset!),
  );
  return bytes.buffer;
}

// Native Building40 uses one indexed primitive per GLB and a separate packed
// view per stream. Reject other layouts instead of dropping unknown attributes.
export async function simplifyBuildingMesh(glb: ArrayBuffer, level: 2 | 3 | 4) {
  await simplifier.ready;
  const header = new Uint32Array(glb, 0, 5);
  const end = 20 + header[3];
  const doc: Document = JSON.parse(
    new TextDecoder().decode(new Uint8Array(glb, 20, header[3])),
  );
  const primitive = doc.meshes[0].primitives[0];
  const attrs = primitive.attributes;
  const position = doc.accessors[attrs.POSITION];
  const index = doc.accessors[primitive.indices];
  const count = position.count;
  const invalid = () => new Error("Unsupported building mesh layout");
  if (
    header[0] !== 0x46546c67 ||
    header[1] !== 2 ||
    doc.buffers.length !== 1 ||
    doc.meshes.length !== 1 ||
    doc.meshes[0].primitives.length !== 1 ||
    primitive.targets ||
    (primitive.mode ?? 4) !== 4 ||
    position.type !== "VEC3" ||
    ![5123, 5125].includes(index.componentType) ||
    index.type !== "SCALAR" ||
    !count ||
    !index.count ||
    index.count % 3 ||
    new Set([...Object.values(attrs), primitive.indices]).size !==
      doc.accessors.length ||
    new Set(doc.accessors.map((a) => a.bufferView)).size !==
      doc.accessors.length
  )
    throw invalid();

  const streams = doc.bufferViews.map((v) => {
    if (v.buffer !== 0 || v.byteStride) throw invalid();
    return new Uint8Array(glb, end + 8 + (v.byteOffset ?? 0), v.byteLength);
  });
  const columns = Object.entries(attrs).map(([name, id]) => {
    const a = doc.accessors[id];
    const width = { VEC2: 2, VEC3: 3, VEC4: 4, SCALAR: 1 }[a.type];
    const view = streams[a.bufferView];
    if (
      a.sparse ||
      a.byteOffset ||
      a.count !== count ||
      a.componentType !== 5126 ||
      view.byteLength !== count * width * 4
    )
      throw invalid();
    return {
      name,
      a,
      width,
      data: new Float32Array(glb, view.byteOffset, count * width),
    };
  });
  const ib = streams[index.bufferView];
  const Index = index.componentType === 5123 ? Uint16Array : Uint32Array;
  if (
    index.byteOffset ||
    index.sparse ||
    ib.byteLength !== index.count * Index.BYTES_PER_ELEMENT
  )
    throw invalid();
  const indices = new Uint32Array(new Index(glb, ib.byteOffset, index.count));
  const positions = columns.find((c) => c.name === "POSITION")!.data;
  // Blender exports triangle corners. Weld only exact matches, including UV
  // seams, window seeds, normals and tangent handedness.
  const unique = new Map<string, number>();
  const weld = new Uint32Array(count);
  for (let i = 0; i < count; i++) {
    const key = columns
      .map((c) => c.data.subarray(i * c.width, (i + 1) * c.width).join(","))
      .join("|");
    if (!unique.has(key)) unique.set(key, i);
    weld[i] = unique.get(key)!;
  }
  for (let i = 0; i < indices.length; i++) {
    if (indices[i] >= count) throw invalid();
    indices[i] = weld[indices[i]];
  }
  const target = 3 * Math.max(1, Math.floor(indices.length / 6));
  const [result] = simplifier.simplify(
    indices,
    positions,
    3,
    target,
    level === 2 ? 0.01 : level === 3 ? 0.02 : 0.04,
    ["Prune"],
  );
  if (!result.length || result.length >= indices.length) return glb;
  const [remap, used] = simplifier.compactMesh(result);
  for (const { a, width, data } of columns) {
    const values = new Float32Array(used * width);
    for (let i = 0; i < remap.length; i++) {
      if (remap[i] < used)
        values.set(data.subarray(i * width, (i + 1) * width), remap[i] * width);
    }
    a.count = used;
    if (a.min || a.max) {
      a.min = Array(width).fill(Infinity);
      a.max = Array(width).fill(-Infinity);
      for (let j = 0; j < values.length; j++) {
        const axis = j % width;
        a.min[axis] = Math.min(a.min[axis], values[j]);
        a.max[axis] = Math.max(a.max[axis], values[j]);
      }
    }
    streams[a.bufferView] = new Uint8Array(values.buffer);
  }
  index.count = result.length;
  if (index.min) index.min = [0];
  if (index.max) index.max = [used - 1];
  streams[index.bufferView] = new Uint8Array(new Index(result).buffer);
  return encode(doc, streams);
}
