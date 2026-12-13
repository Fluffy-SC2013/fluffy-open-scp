import { expect, it } from "vitest";
import { authoringSchema, projectAuthoringSteps } from "./projectAuthoringSteps";
it("uses the saved manifest type over a stale page hint and shows the actual filter flow", () => {
  const flow = projectAuthoringSteps({ manifest: { mod_type: "picture_filter" } }, "map");
  expect(flow.steps.map(s => [s.id, s.optional, s.target])).toEqual([
    ["addFilter", false, "develop"], ["filterBase", false, "develop"],
    ["filterParameters", false, "develop"], ["publication", true, "settings"],
  ]);
  expect(flow.steps.every(s => !s.saved)).toBe(true);
});
it("reads saved filter defaults without inventing completion for missing or invalid bases", () => {
  const manifest = { mod_type: "picture_filter" };
  const entries = [{ base: 0, parameters: { contrast: 1 } }];
  expect(projectAuthoringSteps({ manifest, document: { entries } }).steps.slice(0, 3).every(s => s.saved)).toBe(true);
  expect(projectAuthoringSteps({ manifest, document: { entries: [{ base: 99 }] } }).steps[1]?.saved).toBe(false);
  expect(authoringSchema(manifest)).toBe("schemas/picture_filter/filters.json");
});
it("keeps type-specific tasks and optional defaults separate", () => {
  for (const kind of ["assets", "vanilla_variant", "numeric_tuning", "camera", "map", "map_resources", "road", "code", "gameplay"]) {
    const flow = projectAuthoringSteps({ manifest: { mod_type: kind } });
    expect(flow.kind).toBe(kind);
    expect(flow.steps.at(-1)).toMatchObject({ id: "publication", optional: true, target: "settings" });
  }
  expect(projectAuthoringSteps({ manifest: { mod_type: "road" } }).steps.find(s => s.id === "roadSection")?.optional).toBe(true);
  expect(authoringSchema({ mod_type: "map", map_editor: { schema: "schemas/map/editor-abc.json" } })).toBe("schemas/map/editor-abc.json");
});
