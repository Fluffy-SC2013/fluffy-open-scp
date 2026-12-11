import {
  parseRoadSchema,
  recipeDraft,
  type PavedRecipe,
  type RoadSchema,
} from "./roadSchema";

export const densities = ["low", "medium", "high"] as const;
export type Density = (typeof densities)[number];
export interface RoadCard {
  density: Density;
  schema: RoadSchema;
}
export interface RoadSeries {
  lastEditedIdentity?: number;
  format: "openscp.road-series/2";
  template: RoadSchema;
  assets: RoadCard[];
}
const defaults: Record<Density, PavedRecipe> = {
  low: "lowStreet",
  medium: "mediumStreet",
  high: "highStreet",
};

export function readSeries(raw: RoadSeries | RoadSchema): RoadSeries {
  if (raw.format === "openscp.road-series/2") {
    return {
      ...raw,
      template: parseRoadSchema(JSON.stringify(raw.template)),
      assets: raw.assets.map((row) => ({
        ...row,
        schema: parseRoadSchema(JSON.stringify(row.schema)),
      })),
    };
  }
  const schema = parseRoadSchema(JSON.stringify(raw));
  const density =
    schema.recipe.startsWith("low") || schema.recipe === "dirt"
      ? "low"
      : schema.recipe.startsWith("medium")
        ? "medium"
        : "high";
  return {
    format: "openscp.road-series/2",
    template: parseRoadSchema(JSON.stringify(schema)),
    assets: [{ density, schema }],
  };
}

export function createCard(
  series: RoadSeries,
  density: Density,
  title: string,
  source?: RoadCard,
): RoadCard {
  if (!title.trim() || series.assets.some((a) => a.density === density))
    throw new Error("road_series_duplicate");
  const schema: RoadSchema = JSON.parse(
    JSON.stringify(source?.schema ?? series.template),
  );
  const recipe = defaults[density];
  const section = source?.schema.section?.length
    ? source.schema.section
    : recipeDraft(source?.schema.recipe ?? recipe);
  const ids = new Set(series.assets.map((a) => a.schema.identity));
  do {
    schema.identity = crypto.getRandomValues(new Uint32Array(1))[0];
  } while (!schema.identity || ids.has(schema.identity));
  schema.structures ??= {
    enabled: false,
    bridge: false,
    tunnel: false,
    bridgeSnap: false,
  };
  schema.title = title.trim();
  schema.recipe = recipe;
  schema.baseRecipe = recipe;
  schema.section = section.map((part) => ({
    ...part,
    id: crypto.randomUUID(),
  }));
  delete schema.composition;
  schema.streetlights ??= "original";
  return { density, schema };
}
