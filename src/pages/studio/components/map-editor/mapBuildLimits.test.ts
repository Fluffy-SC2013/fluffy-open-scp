import { expect, it } from "vitest";
import { mapBuildIssues, mapIssueLocation, mapSizeIssue } from "./mapBuildLimits";
import type { MapDraft } from "./mapProject";

it("accepts only one region-filling 8K city and reports legacy dimensions", () => {
  for (const sideMeters of [2048, 4096, 16384, 32768]) {
    expect(mapSizeIssue({ sideMeters, cities: [{ size: 8192 }] } as MapDraft)).toBe("mapEditor.unsupportedRegionSize");
  }
  for (const size of [2048, 4096, 5000]) {
    expect(mapSizeIssue({ sideMeters: 8192, cities: [{ size }] } as MapDraft)).toBe("mapEditor.unsupportedCitySize");
  }
  expect(mapSizeIssue({ sideMeters: 8192, cities: [{ size: 8192, width: 2048 }] } as MapDraft)).toBe("mapEditor.unsupportedCitySize");
});

it("updates missing build requirements as the draft changes", () => {
  const draft = {
    generation: { mode: "empty" }, sideMeters: 8192, cities: [], routes: [],
  } as unknown as MapDraft;
  expect(mapBuildIssues(draft)).toEqual([
    "mapEditor.terrainRequired", "mapEditor.cityRequired", "mapEditor.highwayRequired",
  ]);
  draft.generation.mode = "noise";
  draft.cities.push({ size: 4096 } as MapDraft["cities"][number]);
  draft.routes.push({ id: "h", kind: "highway", vertices: [[0, 0, 0]] });
  expect(mapBuildIssues(draft)).toEqual(["mapEditor.unsupportedCitySize", "mapEditor.highwayRequired"]);
  draft.cities[0]!.nameEn = "Hill";
  expect(mapIssueLocation(draft, "mapEditor.unsupportedCitySize")).toBe("Hill (4096 × 4096 m)");
  draft.cities[0]!.size = 8192;
  draft.routes[0]!.vertices.push([50, 0, 0]);
  expect(mapBuildIssues(draft)).toEqual([]);
  draft.cities[0]!.size = 2048;
  draft.cities.push({ ...draft.cities[0]!, nameEn: "Bay" });
  expect(mapBuildIssues(draft)).toEqual(["mapEditor.tooManyCities"]);
});
