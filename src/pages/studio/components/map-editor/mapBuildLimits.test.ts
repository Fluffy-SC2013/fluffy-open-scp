import { expect, it } from "vitest";
import { mapBuildIssues, mapIssueLocation, mapSizeIssue } from "./mapBuildLimits";
import type { MapDraft } from "./mapProject";

it("validates power-of-two regional dimensions, retail multi-city 2048 m boxes, and 8K single-city mode", () => {
  for (const sideMeters of [5000, 3500, 12000, 32000]) {
    expect(mapSizeIssue({ sideMeters, cities: [] } as unknown as MapDraft)).toBe(
      "mapEditor.unsupportedRegionSize",
    );
  }
  for (const size of [4096, 5000]) {
    expect(
      mapSizeIssue({ sideMeters: 8192, cities: [{ size }] } as MapDraft),
    ).toBe("mapEditor.unsupportedCitySize");
  }
  // 8192 m CityBox works on 8192 m single-city maps, but not on 16384 m or multi-city maps.
  expect(
    mapSizeIssue({ sideMeters: 8192, cities: [{ size: 8192 }] } as MapDraft),
  ).toBeNull();
  expect(
    mapSizeIssue({ sideMeters: 16384, cities: [{ size: 8192 }] } as MapDraft),
  ).toBe("mapEditor.unsupportedCitySize");
  expect(
    mapSizeIssue({
      sideMeters: 8192,
      cities: [{ size: 8192, width: 5000 }],
    } as MapDraft),
  ).toBe("mapEditor.unsupportedCitySize");

  // Retail 2048 m CityBoxes are valid across 2K, 4K, 8K, 16K, and 32K regions when disjoint.
  for (const sideMeters of [2048, 4096, 8192, 16384, 32768]) {
    expect(
      mapSizeIssue({
        sideMeters,
        cities: [{ x: 0, y: 0, size: 2048 }],
      } as MapDraft),
    ).toBeNull();
  }
  expect(
    mapSizeIssue({
      sideMeters: 8192,
      cities: [
        { x: -2048, y: 0, size: 2048 },
        { x: 2048, y: 0, size: 2048 },
      ],
    } as MapDraft),
  ).toBeNull();
  expect(
    mapSizeIssue({
      sideMeters: 8192,
      cities: [
        { x: 0, y: 0, size: 2048 },
        { x: 1024, y: 0, size: 2048 },
      ],
    } as MapDraft),
  ).toBe("mapEditor.cityOverlap");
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
  expect(mapIssueLocation(draft, mapBuildIssues(draft)[0]!)).toBe("Hill ↔ Bay");
});
