import { expect, it } from "vitest";
import { simplifyBuildingMesh } from "./simplifyBuildingMesh";

// One flat panel, triangulated as a fan around a redundant centre vertex.
function panel() {
  const vertices = new Float32Array([
    0, 0, 0, 2, 0, 0, 2, 2, 0, 0, 2, 0, 1, 1, 0,
  ]);
  const uv = new Float32Array([0, 0, 1, 0, 1, 1, 0, 1, 0.5, 0.5]);
  const indices = new Uint32Array([0, 1, 4, 1, 2, 4, 2, 3, 4, 3, 0, 4]);
  const text = JSON.stringify({
    asset: { version: "2.0" },
    buffers: [{ byteLength: 148 }],
    bufferViews: [
      { buffer: 0, byteLength: 60 },
      { buffer: 0, byteOffset: 60, byteLength: 40 },
      { buffer: 0, byteOffset: 100, byteLength: 48 },
    ],
    accessors: [
      {
        bufferView: 0,
        count: 5,
        componentType: 5126,
        type: "VEC3",
        min: [0, 0, 0],
        max: [2, 2, 0],
      },
      { bufferView: 1, count: 5, componentType: 5126, type: "VEC2" },
      { bufferView: 2, count: 12, componentType: 5125, type: "SCALAR" },
    ],
    meshes: [
      {
        primitives: [
          { attributes: { POSITION: 0, TEXCOORD_0: 1 }, indices: 2 },
        ],
      },
    ],
  });
  const length = Math.ceil(text.length / 4) * 4;
  const bytes = new Uint8Array(28 + length + 148);
  new Uint32Array(bytes.buffer, 0, 5).set([
    0x46546c67,
    2,
    bytes.length,
    length,
    0x4e4f534a,
  ]);
  bytes.set(new TextEncoder().encode(text.padEnd(length)), 20);
  new Uint32Array(bytes.buffer, 20 + length, 2).set([148, 0x004e4942]);
  bytes.set(new Uint8Array(vertices.buffer), 28 + length);
  bytes.set(new Uint8Array(uv.buffer), 88 + length);
  bytes.set(new Uint8Array(indices.buffer), 128 + length);
  return bytes.buffer;
}

it("reduces a panel without mutating the source or separating UVs from positions", async () => {
  const input = panel();
  const output = await simplifyBuildingMesh(input, 2);
  expect(new Uint8Array(input)).toEqual(new Uint8Array(panel()));
  const length = new DataView(output).getUint32(12, true);
  const doc = JSON.parse(
    new TextDecoder().decode(new Uint8Array(output, 20, length)),
  );
  expect(doc.accessors.map((a: { count: number }) => a.count)).toEqual([
    4, 4, 6,
  ]);
  const pos = new Float32Array(output, 28 + length, 12);
  const uv = new Float32Array(
    output,
    28 + length + doc.bufferViews[1].byteOffset,
    8,
  );
  for (let i = 0; i < 4; i++) {
    expect(uv[i * 2]).toBe(pos[i * 3] / 2);
    expect(uv[i * 2 + 1]).toBe(pos[i * 3 + 1] / 2);
  }
  expect(await simplifyBuildingMesh(output, 3)).toBe(output);
});

it("rejects corrupted indices before simplification", async () => {
  const input = panel();
  new DataView(input).setUint32(input.byteLength - 4, 99, true);
  await expect(simplifyBuildingMesh(input, 2)).rejects.toThrow();
});
