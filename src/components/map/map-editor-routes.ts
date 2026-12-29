import * as THREE from "three";
import { buildPathLine, buildUnitObject } from "@/render/exec/three/overlays";
import type { Region3DData, StateSource } from "@/lib/region-map";
import { createNativeRoads } from "./map-native-roads";

export interface EditorRouteSpan {
  entryId: number;
  vertices: [number, number, number][];
}

type Point = [number, number, number];
interface Junction {
  routeId: string;
  center: Point;
  axis: [number, number];
  position: Point;
  rotation: number[];
  mouth: Point;
  end: Point;
}

export interface EditorRoute {
  junction?: Junction;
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

const cityRoad = 0x6f3f4505;

// The stock model owns 128 m of carriageway on either side of the exit.
// Split only the corresponding ground span, keeping independent paths separate.
function splitForJunction(
  span: EditorRouteSpan,
  j: Junction,
): EditorRouteSpan[] {
  if (span.entryId !== routeEntries.highway) return [span];
  const [x, y] = j.center;
  const [dx, dy] = j.axis;
  const along = (p: Point) => (p[0] - x) * dx + (p[1] - y) * dy;
  const before: Point[] = [],
    after: Point[] = [];
  let found = false;
  for (let i = 1; i < span.vertices.length; i++) {
    const a = span.vertices[i - 1]!,
      b = span.vertices[i]!;
    if (along(a) <= 0 && along(b) >= 0 && along(b) > along(a)) {
      const t = -along(a) / (along(b) - along(a));
      if (
        Math.hypot(a[0] + t * (b[0] - a[0]) - x, a[1] + t * (b[1] - a[1]) - y) <
        1
      ) {
        let start = i - 1,
          end = i;
        // Rust already fitted the approaches. Ignore sub-centimetre differences
        // between its f32 socket and the JS fraction calculation.
        while (start >= 0 && along(span.vertices[start]!) >= -128.01) start--;
        while (end < span.vertices.length && along(span.vertices[end]!) <= 128.01)
          end++;
        if (start < 0 || end === span.vertices.length) break;
        before.push(...span.vertices.slice(0, start + 1), [
          x - 128 * dx,
          y - 128 * dy,
          j.center[2],
        ]);
        after.push(
          [x + 128 * dx, y + 128 * dy, j.center[2]],
          ...span.vertices.slice(end),
        );
        found = true;
        break;
      }
    }
  }
  return found
    ? [before, after].map((vertices) => ({ entryId: span.entryId, vertices }))
    : [span];
}

export function editorRoadData(
  data: Region3DData,
  routes: EditorRoute[],
  height?: (x: number, y: number) => number,
): Region3DData {
  const template = data.roadAssets?.interchange;
  const junctions = template
    ? routes.flatMap((r) => (r.junction ? [r.junction] : []))
    : [];
  const instances = template
    ? junctions.map(({ position, rotation }) => ({
        ...template,
        position,
        rotation,
      }))
    : [];
  const curves: StateSource["curves"] = [];
  let path = 0;
  for (const route of routes) {
    let spans: EditorRouteSpan[];
    if (route.junction && template) {
      const { mouth, end } = route.junction;
      if (mouth[0] === end[0] && mouth[1] === end[1]) continue;
      const tip: Point = [end[0], end[1], height?.(end[0], end[1]) ?? end[2]];
      spans = [{ entryId: cityRoad, vertices: [mouth, tip] }];
    } else {
      if (!NATIVE_SPAN_KINDS.has(route.kind)) continue;
      const entryId = routeEntries[route.kind];
      spans = route.spans?.length
        ? route.spans
        : entryId
          ? [{ entryId, vertices: route.vertices }]
          : [];
    }
    for (const j of junctions) {
      if (route.id === j.routeId)
        spans = spans.flatMap((s) => splitForJunction(s, j));
    }
    for (const span of spans) {
      path++;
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
    roadAssets:
      data.roadAssets && instances.length
        ? { ...data.roadAssets, instances }
        : data.roadAssets,
    staticLayers: {
      sources: [{ site: "0", origin: [0, 0], bounds: null, maps: [], curves }],
    },
  };
}

export interface SketchColors {
  line: string;
  marker: string;
}

/** A separate set of arrow segments avoids connecting adjacent exits. */
export function createExitSketch(colors: SketchColors) {
  const geometry = new THREE.BufferGeometry();
  const arrows = new THREE.LineSegments(geometry, new THREE.LineBasicMaterial({
    color: colors.marker, depthTest: false, depthWrite: false, transparent: true, toneMapped: false,
  }));
  arrows.renderOrder = 23;
  function update(exits: EditorRoute[]) {
    const count = exits.reduce((sum, r) => sum + 2 * Math.max(0, r.vertices.length - 1), 0);
    let positions = geometry.getAttribute("position");
    if (!positions || positions.count < count) {
      geometry.dispose();
      positions = new THREE.Float32BufferAttribute(new Float32Array(Math.max(24, count * 2) * 3), 3);
      geometry.setAttribute("position", positions);
    }
    let index = 0;
    for (const { vertices } of exits) {
      for (let i = 1; i < vertices.length; i++) {
        for (const [x, y, z] of [vertices[i - 1]!, vertices[i]!])
          positions.setXYZ(index++, x, z + 2, y);
      }
    }
    positions.needsUpdate = true;
    geometry.setDrawRange(0, count);
    geometry.boundingSphere = null;
  }
  return { arrows, update };
}

export interface RouteSketch extends EditorRoute {
  manualElevation?: boolean;
  snapToGround?: boolean;
}

/** Reuse the same buffers and materials while the author adds or moves points. */
export function createRouteSketch(height: (x: number, y: number) => number, water: number, colors: SketchColors) {
  const group = new THREE.Group();
  group.name = "editor-route-network";
  const geometry = new THREE.BufferGeometry();
  const style = { transparent: true, depthTest: false, depthWrite: false, toneMapped: false };
  const line = new THREE.Line(geometry, new THREE.LineBasicMaterial({ ...style, color: colors.line }));
  const markers = new THREE.Points(geometry, new THREE.PointsMaterial({ ...style, color: colors.marker, size: 7, sizeAttenuation: false }));
  line.renderOrder = 21;
  markers.renderOrder = 22;
  group.add(line, markers);
  function update(route?: RouteSketch) {
    const points = route?.vertices ?? [];
    let positions = geometry.getAttribute("position");
    if (!positions || positions.count < points.length) {
      geometry.dispose();
      positions = new THREE.Float32BufferAttribute(new Float32Array(Math.max(32, points.length * 2) * 3), 3);
      geometry.setAttribute("position", positions);
    }
    points.forEach(([x, y, z], i) => {
      const ground = height(x, y);
      const level = route?.manualElevation && z ? Math.max(ground, water) + z
        : route?.snapToGround ? ground : z;
      positions.setXYZ(i, x, level + 2, y);
    });
    positions.needsUpdate = true;
    geometry.setDrawRange(0, points.length);
    geometry.boundingSphere = null;
  }
  return { group, update };
}

export function createEditorRoutes(
  data: Region3DData,
  routes: EditorRoute[],
  pixels: Record<string, ImageData>,
  height: (x: number, y: number) => number,
): THREE.Group {
  const group = new THREE.Group();
  group.name = "editor-route-network";
  const assets = data.roadAssets;
  const model = assets?.interchange?.model;
  const native =
    model !== undefined && assets?.models[model] && pixels[`model:${model}`];
  const scene =
    !native && assets?.interchange
      ? { ...data, roadAssets: { ...assets, interchange: null } }
      : data;
  group.add(
    createNativeRoads(editorRoadData(scene, routes, height), pixels, height),
  );
  for (const route of routes) {
    if (route.junction && native) continue;
    // The preview resamples smoothed/graded routes. Control paths (water, air,
    // missing appearance) must follow the points the author placed, not every
    // generated sample: a marker per sample overlaps into a solid tube.
    // Derived lanes have a polyline but no editable markers.
    const derived = route.controls?.length === 0;
    const controls = derived
      ? route.vertices
      : (route.controls ?? route.vertices);
    const points = controls.map(([x, y, z]) => new THREE.Vector3(x, z + 2, y));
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
    // Show the snapped alignment while retaining only authored point handles.
    const path = route.controls?.length && ["shipping", "rail", "highway"].includes(route.kind)
      ? route.vertices.map(([x, y, z]) => new THREE.Vector3(x, z + 2, y))
      : points;
    const line = buildPathLine(THREE, path);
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
