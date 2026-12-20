/** @file Adapter for a resolved map editor preview and its world-space plot bounds. */
import type { Region3DData, StateSource } from "@/lib/region-map";

/** @summary Render a copy of the current draft. The editor supplies polylines,
 * whereas the retail exporter supplies cubic control points.
 */
export async function renderDraft(data: Region3DData) {
  const sources: StateSource[] = [];
  const half = data.size * data.metersPerPixel / 2;
  for (const plot of data.plots.filter(p => p.kind === "city")) {
    const w = plot.width ?? plot.size ?? 2048;
    const h = plot.height ?? plot.size ?? 2048;
    if (w !== h || w <= 0 || w % data.metersPerPixel ||
        Math.max(Math.abs(plot.x), Math.abs(plot.y)) + w / 2 > half)
      throw new Error("mapEditor.isoPlots");
    sources.push({
      site: plot.uid, origin: [plot.x, plot.y], maps: [], curves: [],
      bounds: [plot.x-w/2, plot.y-h/2, plot.x+w/2, plot.y+h/2],
    });
  }
  const routes = data.resolvedRouteSpans ?? data.resolvedRoutes ?? [];
  const legend = routes.filter(r => ["highway","road","rail"].includes(r.kind) && r.vertices.length > 1)
    .map(r => ({ rail: r.kind === "rail", polyline: true as const, points: r.vertices }));
  const textures: Record<string, string> = {
    height: data.heightPngBase64, ground: data.groundPngBase64,
  };
  if (data.waterFoamPngBase64) textures.foam = data.waterFoamPngBase64;
  for (const [key, value] of Object.entries(data.terrainTextures ?? {}))
    if (value) textures[key] = value;
  const { renderIso } = await import("../../../../../probes/region/iso-scene.js");
  return renderIso({
    editor: true, textures,
    data: {
      ...data, legend, forestModels: data.forestModels ?? [],
      staticLayers: {
        template: "Region", sources,
        cities: sources.map(({site}) => ({ site, environment: "", version: 0 })),
      },
    },
  });
}
