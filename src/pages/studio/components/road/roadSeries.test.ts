import { describe, expect, it } from "vitest";
import { createCard, readSeries } from "./roadSeries";
import type { RoadSchema } from "./roadSchema";

const original: RoadSchema = {
  format: "openscp.road-asset/1",
  title: "Canal",
  description: "",
  identity: 11,
  recipe: "highStreet",
  gamePackage: "game.package",
  scriptsPackage: "scripts.package",
};
describe("road density series", () => {
  it("inherits an edited high density cross-section into independently editable lower densities", () => {
    const series = readSeries(original);
    const high = series.assets[0];
    expect(high.density).toBe("high");
    high.schema.section = [{ kind: "forward", width: 3.75, id: "lane" }];
    const low = createCard(series, "low", " Canal Lane ", high);
    expect(low.schema.section?.[0]).toMatchObject({
      kind: "forward",
      width: 3.75,
    });
    expect(low.schema.section?.[0].id).not.toBe("lane");
    expect(low.schema.identity).not.toBe(high.schema.identity);
    expect(low.schema.recipe).toBe("lowStreet");
    series.assets.push(low);
    const medium = createCard(series, "medium", "Canal Street", low);
    low.schema.section![0].width = 4;
    expect(medium.schema.section![0].width).toBe(3.75);
    series.assets.push(medium);
    expect(readSeries(series)).toEqual(series);
    expect(() => createCard(series, "low", "Duplicate", high)).toThrow();
  });
});
