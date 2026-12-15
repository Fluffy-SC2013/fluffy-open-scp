import assert from "node:assert/strict";
import test from "node:test";
import { remap } from "./stream_traffic.mjs";

const entries = {
  0: { steps: [{ tgi: { group: 2, instance: 11 } }] },
  8: { steps: [{ tgi: { group: 3, instance: 11 } }] },
};
const catalog = {
  environment: 1,
  index_verified: true,
  entries: [[11, 3], [11, 2], [11, 4], null].map((graphics) => ({ graphics })),
};
test("catalog reorder preserves group and instance, unknowns stay unmapped", () => {
  assert.deepEqual(remap(catalog, 1, entries), [8, 0, undefined, null]);
});
test("never reuse an unverified table or another environment", () => {
  assert.throws(() => remap(catalog, 2, entries));
  assert.throws(() => remap({ ...catalog, index_verified: false }, 1, entries));
});
