import * as THREE from "three";
import { buildPathLine, buildUnitObject } from "@/render/exec/three/overlays";
import type { Region3DData, StateSource } from "@/lib/region-map";
import { createNativeRoads } from "./map-native-roads";

export interface EditorRoute {
  id: string;
  kind: string;
  vertices: [number, number, number][];
}
// Verified Half Coast native path entries. Unresolved road types stay control paths.
export const routeEntries: Record<string, number> = {
  highway: 0x017a430a,
  rail: 0x7b7a0394,
};

export function editorRoadData(
  data: Region3DData,
  routes: EditorRoute[],
): Region3DData {
  const curves: StateSource["curves"] = [];
  for (const [path, route] of routes.entries()) {
    const entryId = routeEntries[route.kind];
    if (!entryId) continue;
    for (let i = 1; i < route.vertices.length; i++) {
      const a = route.vertices[i - 1]!,
        b = route.vertices[i]!;
      const mix = (t: number): [number, number, number] => [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
      ];
      curves.push({
        entryId,
        path,
        controls: [[...a], mix(1 / 3), mix(2 / 3), [...b]],
      });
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
    const points = route.vertices.map(
      ([x, y, z]) => new THREE.Vector3(x, z + 2, y),
    );
    // Loaded road appearances use native geometry; water/air/unresolved types
    // remain explicit control paths rather than painted roads.
    const appearance = routeEntries[route.kind];
    if (
      appearance &&
      (data.roadAssets?.ribbons[appearance]?.some(
        (ribbon) => pixels[ribbon.texture],
      ) ||
        data.roadAssets?.sweeps[appearance]?.some(
          (sweep) => pixels[`model:${sweep.model}`],
        ))
    )
      continue;
    const routeGroup = new THREE.Group();
    routeGroup.name = `editor-route-${route.id}`;
    const line = buildPathLine(THREE, points);
    if (line) routeGroup.add(line);
    for (const [index, point] of points.entries()) {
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
