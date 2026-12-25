import { expect, it } from "vitest";
import { evaluateTrial, nextLink, sideAnchor, freeSlots, planNearby, validAnnexes } from "./annex";

const rows = [..."BCDEF"].map((name, slot) => ({ name, slot, model: name + ".lotm", radius: 500, limit: 1 }));
it("keeps native quota slots stable and rejects aliases, overflow and existing reservations", () => {
  const plan = planNearby(rows);
  expect(plan[2]).toMatchObject({ moduleResource: 0x7d116998, hostLimitProperty: 0x0cc8be53 });
  expect(planNearby(rows.slice(1))).toEqual(plan.slice(1));
  expect(freeSlots(rows.slice(1))[0]).toBe(0);
  expect(() => planNearby(rows, [plan[1].moduleResource])).toThrow();
  for (const patch of [{ slot: 16 }, { slot: 1 }, { name: " C " }, { radius: NaN }, { limit: 1.5 }])
    expect(validAnnexes([{ ...rows[0], ...patch }, ...rows.slice(1)], () => true)).toBe(false);
});
it("checks planar range and resets counts for each host", () => {
  const [b,c] = rows;
  const trials = [{ slot: b.slot, x: 300, y: 400 }];
  expect(evaluateTrial(b, trials, 1, 2).reason).toBe("full");
  expect(evaluateTrial(c, trials, 300, 400).reason).toBe("occupied");
  expect(evaluateTrial(c, trials, -300, 400).reason).toBe("inside");
  expect(evaluateTrial(c, trials, -301, 400).reason).toBe("outside");
  expect(evaluateTrial(b, [], 300, 400).reason).toBe("inside");
});

it("reserves each side once and excludes free placement on locked sides", () => {
  const left = { ...rows[0], mode: "left" as const };
  const right = { ...rows[1], mode: "right" as const };
  expect(validAnnexes([left, right, rows[2]], () => true)).toBe(true);
  expect(validAnnexes([left, { ...right, mode: "left" }], () => true)).toBe(false);
  expect(validAnnexes([{ ...left, limit: 2 }], () => true)).toBe(false);
  expect(sideAnchor(left, 60, 40)).toBe(-50);
  expect(sideAnchor(right, 60, 40)).toBe(50);
  expect(evaluateTrial(left, [], 50, 0, -50).reason).toBe("wrongSide");
  expect(evaluateTrial(left, [], -50, 0, -50).reason).toBe("inside");
  expect(evaluateTrial(right, [], 50, 1, 50).reason).toBe("wrongSide");
});
it("chains adjacent models at their respective depths and checks radius", () => {
  const row = { ...rows[2], mode: "adjacent" as const, radius: 80, limit: 3 };
  const anchor = nextLink(60, 40, []);
  expect(anchor).toBe(50);
  const trials = [{ slot: row.slot, x: 0, y: 50, depth: 40 }];
  const second = nextLink(60, 20, trials);
  expect(second).toBe(80);
  expect(evaluateTrial(row, trials, 0, 80, second).reason).toBe("inside");
  expect(evaluateTrial(row, trials, 0, 75, second).reason).toBe("wrongSide");
  expect(evaluateTrial(row, trials, 0, 90, 90).reason).toBe("outside");
});

it("accepts imported scene paths and rejects stale or escaping references", () => {
  const valid = (scene: unknown) => validAnnexes([{ ...rows[0], scene }], () => true);
  expect(valid("assets/scenes/ab12.json")).toBe(true);
  const project = "a".repeat(32);
  expect(validAnnexes([{...rows[0],project}], () => true)).toBe(true);
  expect(validAnnexes(rows.map(row=>({...row,project})), () => true)).toBe(false);
  expect(validAnnexes([{...rows[0],project:"../host"}], () => true)).toBe(false);
  for (const path of ["../b.json", "assets/scenes/../b.json", "b.lotm", null])
    expect(valid(path)).toBe(false);
});
