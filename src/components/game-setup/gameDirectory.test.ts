import { expect, it } from "vitest";
import { gameDirectoryCandidates, gameDirectoryContext } from "./gameDirectory";
const usable = { path: "D:/Game/SimCityData", exists: true, isDirectory: true, accessible: true, hasPackageMarker: true };
it("requires actual native resource evidence, not just an existing folder", () => {
  expect(gameDirectoryContext({ gameDataPath: usable.path, gameDirectory: usable }).ready).toBe(true);
  for (const field of ["isDirectory", "accessible", "hasPackageMarker"] as const) {
    expect(gameDirectoryContext({ gameDataPath: usable.path, gameDirectory: { ...usable, [field]: false } }).ready).toBe(false);
  }
  expect(gameDirectoryContext({ gameDataPath: "D:/Game/SimCityUserData" }).ready).toBe(false);
});
it("filters unusable candidates and deduplicates Windows path aliases without choosing an instance", () => {
  const candidates = gameDirectoryCandidates([
    usable, { ...usable, path: "\\\\?\\D:\\Game\\SimCityData\\" },
    { ...usable, path: "D:/Second/SimCityData" },
    { ...usable, path: "D:/Game/SimCityUserData", hasPackageMarker: false },
    { ...usable, path: "D:/Missing/SimCityData", accessible: false },
  ]);
  expect(candidates.map(value => value.path)).toEqual([usable.path, "D:/Second/SimCityData"]);
});
