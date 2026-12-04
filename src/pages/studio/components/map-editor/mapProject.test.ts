import { describe, expect, it } from "vitest";
import {
  appendRoute,
  clone,
  normalizeImportedTerrain,
  routeVertexHeight,
  setSeaLevel,
  type MapDraft,
  type RouteKind,
} from "./mapProject";

/** The native R2.2 half-coast routes: road and rail at +24 m, boat lanes at +7 m. */
function draft(): MapDraft {
  return {
    version: 1,
    sideMeters: 8192,
    seaLevel: -870,
    generation: {
      mode: "coastal",
      seed: 523,
      base: -870,
      amplitude: 24,
      frequency: 4,
      asset: "",
    },
    cities: [],
    strokes: [],
    routes: [
      {
        id: "route-0",
        kind: "highway",
        vertices: [
          [2048, -4096, -846],
          [2048, 4096, -846],
        ],
      },
      {
        id: "route-1",
        kind: "shipping",
        vertices: [
          [-1024, 0, -863],
          [-220, 0, -863],
        ],
      },
      {
        id: "route-2",
        kind: "shore",
        vertices: [
          [-220, 0, -863],
          [-64, 0, -863],
        ],
      },
      {
        id: "route-3",
        kind: "air",
        vertices: [
          [0, 0, -570],
          [512, 0, -570],
        ],
      },
    ],
  };
}

describe("ship lanes follow the water surface", () => {
  it("keeps boat lanes 7 m above the new surface and leaves land, rail and air lanes where they are", () => {
    const before = draft();
    const next = clone(before);
    setSeaLevel(next, -800);
    expect(next.seaLevel).toBe(-800);
    expect(
      next.routes.find((route) => route.id === "route-1")!.vertices,
    ).toEqual([
      [-1024, 0, -793],
      [-220, 0, -793],
    ]);
    expect(
      next.routes.find((route) => route.id === "route-2")!.vertices,
    ).toEqual([
      [-220, 0, -793],
      [-64, 0, -793],
    ]);
    expect(next.routes.find((route) => route.id === "route-0")).toEqual(
      before.routes[0],
    );
    expect(next.routes.find((route) => route.id === "route-3")).toEqual(
      before.routes[3],
    );
    // A round trip restores the authored lanes.
    setSeaLevel(next, -870);
    expect(next).toEqual(before);
  });
  it("re-glues boat lanes that drifted from the surface, whatever height they were saved at", () => {
    const next = draft();
    next.routes[1]!.vertices = [
      [-1024, 0, -846],
      [-220, 0, -900],
    ];
    setSeaLevel(next, -900);
    expect(next.routes[1]!.vertices.map((point) => point[2])).toEqual([
      -893, -893,
    ]);
  });
  it("starts every new lane empty; the author places each point on its own surface", () => {
    const next = draft();
    const lanes = (
      ["highway", "road", "rail", "shipping", "shore", "air"] as const
    ).map((kind) => appendRoute(next, kind as RouteKind));
    // No preset points anywhere: where a lane runs is the author's decision.
    expect(lanes.map((lane) => lane.vertices)).toEqual([
      [],
      [],
      [],
      [],
      [],
      [],
    ]);
    expect(routeVertexHeight("highway", -870)).toBe(-846);
    expect(routeVertexHeight("shipping", -870)).toBe(-863);
    expect(routeVertexHeight("shore", -800)).toBe(-793);
    expect(routeVertexHeight("air", -870)).toBe(-570);
  });
});

it("new road and rail lanes opt into ground snapping without rewriting existing lanes", () => {
  const doc = draft();
  const original = clone(doc.routes);
  for (const kind of ["highway", "road", "rail"] as const)
    expect(appendRoute(doc, kind).snapToGround).toBe(true);
  expect(appendRoute(doc, "shipping").snapToGround).toBe(false);
  expect(doc.routes.slice(0, original.length)).toEqual(original);
});

describe("fresh grayscale imports get a stock-like vertical envelope", () => {
  it("lifts a low import, moves the sea with it and deepens the water", () => {
    const before = draft();
    before.seaLevel = -1000;
    before.routes[1]!.vertices = before.routes[1]!.vertices.map(
      ([x, y]) => [x, y, -993],
    );
    const next = normalizeImportedTerrain(before, -680);
    expect(next.generation.offset).toBe(880);
    expect(next.generation.reliefScale).toBe(6);
    expect(next.seaLevel).toBe(-120);
    // Ship lanes stay 7 m above the moved surface.
    expect(next.routes[1]!.vertices.map((point) => point[2])).toEqual([
      -113, -113,
    ]);
    // Land, rail and air lanes keep their authored heights.
    expect(next.routes[0]).toEqual(before.routes[0]);
    expect(next.routes[3]).toEqual(before.routes[3]);
  });
  it("leaves an import that already reaches the stock band alone", () => {
    const next = normalizeImportedTerrain(draft(), 900);
    expect(next.generation.offset).toBe(0);
    expect(next.generation.reliefScale).toBeUndefined();
    expect(next.seaLevel).toBe(-870);
  });
});
