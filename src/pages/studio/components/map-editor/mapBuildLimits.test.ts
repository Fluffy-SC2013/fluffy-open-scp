import { expect, it } from "vitest";
import { mapSizeIssue } from "./mapBuildLimits";
import type { MapDraft } from "./mapProject";
it("explains unsupported region and city sizes before building, including rectangular overrides", () => {
  for (const sideMeters of [5000,3500,16384,32000]) {
    expect(mapSizeIssue({sideMeters,cities:[]} as unknown as MapDraft)).toBe("mapEditor.unsupportedRegionSize");
  }
  for (const size of [2048,4096,5000]) {
    expect(mapSizeIssue({sideMeters:8192,cities:[{size}]} as MapDraft)).toBe("mapEditor.unsupportedCitySize");
  }
  expect(mapSizeIssue({sideMeters:8192,cities:[{size:8192}]} as MapDraft)).toBeNull();
  expect(mapSizeIssue({sideMeters:8192,cities:[{size:8192,width:5000}]} as MapDraft)).toBe("mapEditor.unsupportedCitySize");
});
