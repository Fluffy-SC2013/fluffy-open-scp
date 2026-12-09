import * as THREE from "three";
import { buildPathLine, buildUnitObject } from "@/render/exec/three/overlays";
import type { Region3DData, StateSource } from "@/lib/region-map";
import { createNativeRoads } from "./map-native-roads";

export interface EditorRouteSpan {
  entryId: number;
  vertices: [number, number, number][];
}

export interface EditorRoute {
  id: string;
  kind: string;
  vertices: [number, number, number][];
  /** Authored points when `vertices` was resampled for grading/smoothing. */
  controls?: [number, number, number][];
  spans?: EditorRouteSpan[];
}
// Verified Half Coast native path entries. Unresolved road types stay control paths.
export const routeEntries: Record<string, number> = {
  highway: 0x017a430a,
  rail: 0x7b7a0394,
};

/**
 * Only authored roads carry native span geometry (ground/bridge/tunnel). Water and air lanes
 * are planning control paths: resolving their path entry extrudes the lane ribbon into a
 * thick tube instead of the line between the authored points.
 */
const NATIVE_SPAN_KINDS = new Set(["road", "highway", "rail"]);

function hasNativeAppearance(
  data: Region3DData,
  pixels: Record<string, ImageData>,
  entryId: number | undefined,
): boolean {
  if (!entryId) return false;
  return Boolean(
    data.roadAssets?.ribbons[entryId]?.some(
      (ribbon) => pixels[ribbon.texture],
    ) ||
      data.roadAssets?.sweeps[entryId]?.some(
        (sweep) => pixels[`model:${sweep.model}`],
      ),
  );
}

export function editorRoadData(
  data: Region3DData,
  routes: EditorRoute[],
): Region3DData {
  const curves: StateSource["curves"] = [];
  for (const [path, route] of routes.entries()) {
    if (!NATIVE_SPAN_KINDS.has(route.kind)) continue;
    const spans =
      route.spans && route.spans.length > 0
        ? route.spans
        : routeEntries[route.kind]
          ? [{ entryId: routeEntries[route.kind]!, vertices: route.vertices }]
          : [];
    for (const span of spans) {
      for (let i = 1; i < span.vertices.length; i++) {
        const a = span.vertices[i - 1]!,
          b = span.vertices[i]!;
        const mix = (t: number): [number, number, number] => [
          a[0] + (b[0] - a[0]) * t,
          a[1] + (b[1] - a[1]) * t,
          a[2] + (b[2] - a[2]) * t,
        ];
        curves.push({
          entryId: span.entryId,
          path,
          controls: [[...a], mix(1 / 3), mix(2 / 3), [...b]],
        });
      }
    }
  }
  return {
    ...data,
    staticLayers: {
      sources: [{ site: "0", origin: [0, 0], bounds: null, maps: [], curves }],
    },
  };
}

/** Same path-point spheres and cyan polyline as Property Viewer, in map-local axes. */
export function createEditorRoutes(
  data: Region3DData,
  routes: EditorRoute[],
  pixels: Record<string, ImageData>,
  height: (x: number, y: number) => number,
): THREE.Group {
  const group = new THREE.Group();
  group.name = "editor-route-network";
  group.add(createNativeRoads(editorRoadData(data, routes), pixels, height));
  for (const route of routes) {
    // The preview resamples smoothed/graded routes. Control paths (water, air,
    // missing appearance) must follow the points the author placed, not every
    // generated sample: a marker per sample overlaps into a solid tube.
    // Derived lanes have a polyline but no editable markers.
    const derived = route.controls?.length === 0;
    const controls = derived ? route.vertices : (route.controls ?? route.vertices);
    const points = controls.map(
      ([x, y, z]) => new THREE.Vector3(x, z + 2, y),
    );
    // Loaded road appearances use native geometry; water/air/unresolved types
    // remain explicit control paths rather than painted roads.
    const entryIds =
      route.spans && route.spans.length > 0 && NATIVE_SPAN_KINDS.has(route.kind)
        ? route.spans.map((s) => s.entryId)
        : [routeEntries[route.kind]];
    if (
      entryIds.length > 0 &&
      entryIds.every((id) => hasNativeAppearance(data, pixels, id))
    )
      continue;
    const routeGroup = new THREE.Group();
    routeGroup.name = `editor-route-${route.id}`;
    const line = buildPathLine(THREE, points);
    if (line) routeGroup.add(line);
    for (const [index, point] of (derived ? [] : points).entries()) {
      const marker = buildUnitObject(THREE, {
        kind: "pathPoint",
        index,
        pointIndex: index,
        point: [point.x, point.y, point.z],
        tangent: null,
        fields: [],
      });
      if (marker) {
        marker.scale.setScalar(16);
        routeGroup.add(marker);
      }
    }
    routeGroup.traverse((object) => {
      object.renderOrder = 8;
      if (object instanceof THREE.Mesh || object instanceof THREE.Line) {
        const material = object.material as THREE.Material;
        // Water is transparent and renders after opaque objects. Keep control
        // overlays in that queue too so the later water pass cannot cover them.
        material.transparent = true;
        material.depthTest = false;
        material.depthWrite = false;
      }
    });
    group.add(routeGroup);
  }
  return group;
}
