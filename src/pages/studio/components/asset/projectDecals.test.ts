import { expect, it } from "vitest";
import { useRasterSession } from "@/components/raster/useRasterSession";
import { projectDecal, resolveArtwork, thumbnail } from "./projectDecals";
import { createPlacedDecal, restoreDecalSources, writeDecalSources } from "./workbenchDecals";
import { schemaUnitJson, unitsFromSchema } from "@/pages/packages/components/property-editor/peSchemaDoc";

it.each(["decal-sign", "decal-graffiti"] as const)("saves and restores %s without an open package", (profile) => {
  const session = useRasterSession();
  session.profile.value = profile;
  session.create(128, 64);
  expect(() => projectDecal(session.snapshot(), 42)).toThrow("DECAL_EMPTY");
  session.doc.value!.pixels[0] = 255;
  const art = projectDecal(session.snapshot(), 42);
  const { texture, placement } = resolveArtwork(art);
  expect(texture.materialInstance).toBe(profile === "decal-sign" ? 0x73684efc : 0xe5390a98);
  expect(texture.aspectRatio).toBe(2);
  expect(thumbnail(art.source.artwork!)).toContain("data:image/png;base64,");
  const unit = createPlacedDecal(art.id, { ...art.source, surfaceAligned: true }, placement, 0, [3, 4, 5]);
  const doc = { $schema: "openscp.lot-asset/1", units: [schemaUnitJson(unit)] };
  writeDecalSources(doc, [unit]);
  const saved = JSON.parse(JSON.stringify(doc));
  const restored = unitsFromSchema(saved);
  restoreDecalSources(saved, restored);
  expect(restored[0]).toMatchObject({ decalSource: unit.decalSource, decalId: art.id });
});

it("keeps native sweep direction, speed and linear viewer brightness on reopening", () => {
  const s = useRasterSession();
  s.profile.value = "decal-sign";
  s.create(64,32);
  s.doc.value!.pixels[0] = 255;
  s.decal.value.sign = { effect:"marquee", axis:"vertical", speed:0.37 };
  const result = resolveArtwork(projectDecal(s.snapshot(), 20));
  expect(result.texture.colors?.[0]).toEqual([1,1,1,-120]);
  expect(result.texture.colors?.[2][3]).toBeCloseTo(-121.2);
  expect(result.placement.materialData).toEqual([0.4,0.37,0.1]);
});
