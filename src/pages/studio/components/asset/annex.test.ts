import { expect, it } from "vitest";
import { evaluateTrial, freeSlots, planNearby, validAnnexes } from "./annex";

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
