import { describe, expect, it } from "vitest";
import { projectCapabilities } from "./projectCapabilities";
const engine = { format: "openscp.mod", manifest_version: 2, origin: "openscp", engine: { enabled: true, version: 1 } };
const context = { manifestReady: true, folderPath: "D:/mods/Existing" };

describe("existing saved-project capability contracts", () => {
  it.each([
    ["assets", false, true], ["vanilla_variant", false, false], ["map_resources", false, true],
    ["picture_filter", true, true], ["camera", true, true], ["road", true, true],
    ["numeric_tuning", true, true],
    ["code", false, false], ["gameplay", false, false],
  ])("keeps capture exclusion and saved-build availability for %s", (kind, excludesCapture, builds) => {
    const result = projectCapabilities({ ...engine, mod_type: kind }, context);
    expect(result.capture).toBe(!excludesCapture);
    expect(result.buildAvailable).toBe(builds);
  });
  it("preserves old map workflows and explicitly authored map drafts", () => {
    expect(projectCapabilities({ mod_type: "map" }, context).mapEditor).toBe(true);
    expect(projectCapabilities({ ...engine, mod_type: "map", workflow: "half-coast" }, context).mapEditor).toBe(true);
    for (const workflow of ["original", "generated", "whole-region"]) {
      const manifest = { ...engine, mod_type: "map", workflow };
      expect(projectCapabilities(manifest, context).mapEditor).toBe(false);
      expect(projectCapabilities(manifest, context).buildAvailable).toBe(false);
      expect(projectCapabilities({ ...manifest, map_editor: { schema: "existing" } }, context).mapEditor).toBe(true);
    }
  });
  it("keeps road engine gating and the native build alias used by capture", () => {
    expect(projectCapabilities({ mod_type: "road" }, context).road).toBe(false);
    expect(projectCapabilities({ ...engine, mod_type: "road" }, context).road).toBe(true);
    const alias = projectCapabilities({ mod_type: "assets", build: { kind: "road" } }, context);
    expect(alias.kind).toBe("assets");
    expect(alias.captureKind).toBe("road");
    expect(alias.capture).toBe(false);
  });
  it("preserves legacy aliases and never mutates persisted configuration", () => {
    const manifest = Object.freeze({ modType: "CAMERA", custom: { retained: true } });
    expect(projectCapabilities(manifest, context).camera).toBe(true);
    expect(projectCapabilities({ workflow: "generated" }, context).kind).toBe("map");
    expect(projectCapabilities({}, context).kind).toBe("assets");
    expect(manifest.modType).toBe("CAMERA");
  });
  it("requires a loaded manifest and project location and preserves variant source gating", () => {
    const manifest = { ...engine, mod_type: "vanilla_variant", vanillaVariant: { packagePath: "existing.package", lot: "ExistingLot" } };
    expect(projectCapabilities(manifest, context).buildAvailable).toBe(true);
    expect(projectCapabilities(manifest, { ...context, manifestReady: false }).buildAvailable).toBe(false);
    expect(projectCapabilities(manifest).buildAvailable).toBe(false);
    expect(projectCapabilities({ ...manifest, vanillaVariant: { packagePath: "missing-lot" } }, context).buildAvailable).toBe(false);
  });
});
