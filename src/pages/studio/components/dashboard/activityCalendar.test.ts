import { expect, it } from "vitest";
import { activityCalendar, activityYears } from "./activityCalendar";
it("keeps leap days, UTC buckets, known zeros and uncovered dates distinct", () => {
  const days = [{ dayStartMs: Date.UTC(2024, 1, 29, 23), created: 2, updated: 3 }, { dayStartMs: Date.UTC(2024, 2, 1), created: 0, updated: 0 }];
  const calendar = activityCalendar(days, 2024);
  expect(calendar.cells.filter(day => day.inYear)).toHaveLength(366);
  expect(calendar.cells.find(day => day.time === Date.UTC(2024, 1, 29))).toMatchObject({ total: 5, level: 4 });
  expect(calendar.cells.find(day => day.time === Date.UTC(2024, 2, 1))).toMatchObject({ total: 0, level: 0 });
  expect(calendar.cells.find(day => day.time === Date.UTC(2024, 0, 1))).toMatchObject({ total: null, level: -1 });
  expect(calendar).toMatchObject({ total: 5, covered: 2, active: 1, max: 5 });
});
it("limits year navigation and totals to actual coverage across a year boundary", () => {
  const days = [2025, 2026].map(year => ({ dayStartMs: Date.UTC(year, 0, 1), created: 1, updated: 0 }));
  expect(activityYears(days, 2027)).toEqual([2026, 2025]);
  expect(activityCalendar(days, 2026)).toMatchObject({ total: 1, covered: 1 });
  expect(activityYears([], 2027)).toEqual([2027]);
});
