import { describe, expect, it } from "vitest";
import * as THREE from "three";
import { createExitSketch, createRouteSketch, createEditorRoutes, editorRoadData } from "./map-editor-routes";
import { PATH_LINE_COLOR } from "@/render/exec/three/overlays";
import type { Region3DData } from "@/lib/region-map";

const data = {
  size: 512,
  metersPerPixel: 16,
  originWorld: [-4096, -4096],
} as Region3DData;
describe("authored map routes", () => {
  const colors = { line: "blue", marker: "yellow" };
  it("moves independent exit arrows without rebuilding the geometry", () => {
    const sketch = createExitSketch(colors);
    const arrow = (x: number) => ({ id: String(x), kind: "exit", vertices: [[x,0,1],[x,50,1]] as [number,number,number][] });
    sketch.update([arrow(5), arrow(90)]);
    const geometry = sketch.arrows.geometry;
    const positions = geometry.getAttribute("position");
    expect(geometry.drawRange.count).toBe(4);
    expect(positions.getX(2)).toBe(90);
    sketch.update([arrow(20)]);
    expect(geometry.getAttribute("position")).toBe(positions);
    expect(positions.getX(0)).toBe(20);
    expect(geometry.drawRange.count).toBe(2);
    sketch.update([]);
    expect(geometry.drawRange.count).toBe(0);
  });
  it("keeps the sketch buffers while adding points and respects road lifts and water", () => {
    const sketch = createRouteSketch(() => -30, -10, colors);
    const line = sketch.group.children[0] as THREE.Line;
    sketch.update({id:"r", kind:"rail", manualElevation:true, snapToGround:true, vertices:[[0,0,0],[100,0,12]]});
    const positions = line.geometry.getAttribute("position");
    expect(positions.getY(0)).toBe(-28);
    expect(positions.getY(1)).toBe(4);
    sketch.update({id:"s", kind:"shipping", vertices:[[0,0,-10]]});
    expect(line.geometry.getAttribute("position")).toBe(positions);
    expect(positions.getY(0)).toBe(-8);
    expect(line.geometry.drawRange.count).toBe(1);
    sketch.update();
    expect(line.geometry.drawRange.count).toBe(0);
  });
  it("shows derived nearshore lines without editable control handles", () => {
    const group = createEditorRoutes(data, [{
      id: "auto-shore-0", kind: "shore", controls: [],
      vertices: [[-32, 100, -863], [-32, 0, -863]],
    }], {}, () => -870);
    const lane = group.getObjectByName("editor-route-auto-shore-0")!;
    expect(lane.children).toHaveLength(1);
    expect(lane.children[0]).toBeInstanceOf(THREE.Line);
  });
  it("uses Property Viewer path points without connecting independent waterways", () => {
    const routes = [0, 1].map((id) => ({
      id: String(id),
      kind: "shipping",
      vertices: [
        [id * 200, 10, -863],
        [id * 200, 100, -863],
      ] as [number, number, number][],
    }));
    const group = createEditorRoutes(data, routes, {}, () => -870);
    const paths = group.children.filter((child) =>
      child.name.startsWith("editor-route-"),
    );
    expect(paths).toHaveLength(2);
    for (const path of paths) {
      expect(
        path.children.filter((child) => child instanceof THREE.Mesh),
      ).toHaveLength(2);
      const line = path.children.find(
        (child) => child instanceof THREE.Line,
      ) as THREE.Line<THREE.BufferGeometry, THREE.LineBasicMaterial>;
      expect(line.material.color.getHex()).toBe(PATH_LINE_COLOR);
      expect(line.material.transparent).toBe(true);
      expect(line.geometry.getAttribute("position").getY(0)).toBe(-861);
      expect(line.geometry.getAttribute("position").getZ(0)).toBe(10);
    }
  });
  it("keeps water lanes as control lines even when their entry has native geometry", () => {
    const scene = {
      ...data,
      roadAssets: {
        instances: [],
        sweeps: {},
        models: {},
        textures: { "9": "native" },
        unsupportedComponents: [],
        ribbons: {
          [0x04f90ccd]: [
            {
              component: 1,
              offset: [0, 0, 0],
              scale: [1, 1, 1],
              worldSize: [32, 16],
              texture: 9,
              uvStart: [0, 0],
              uvEnd: [1, 1],
            },
          ],
        },
      },
    } as Region3DData;
    const routes = [
      {
        id: "shore",
        kind: "shore",
        vertices: [
          [-100, 200, -863],
          [300, 400, -863],
        ] as [number, number, number][],
        spans: [
          {
            entryId: 0x04f90ccd,
            vertices: [
              [-100, 200, -863],
              [300, 400, -863],
            ] as [number, number, number][],
          },
        ],
      },
    ];
    expect(
      editorRoadData(scene, routes).staticLayers?.sources[0]?.curves,
    ).toHaveLength(0);
    const pixels = {
      "9": {
        width: 1,
        height: 1,
        data: new Uint8ClampedArray([255, 255, 255, 255]),
      } as ImageData,
    };
    const group = createEditorRoutes(scene, routes, pixels, () => -870);
    const line = group.children.find((child) =>
      child.name.startsWith("editor-route-"),
    );
    expect(line).toBeTruthy();
    expect(line!.children.some((child) => child instanceof THREE.Line)).toBe(
      true,
    );
  });
  it("draws control paths through the authored points, not every resampled vertex", () => {
    // A smoothed 3-point shore lane arrives resampled to many vertices.
    const sampled = Array.from(
      { length: 61 },
      (_, i) => [i * 10, 200, -863] as [number, number, number],
    );
    const routes = [
      {
        id: "shore",
        kind: "shore",
        vertices: sampled,
        controls: [
          [0, 200, -863],
          [300, 260, -863],
          [600, 200, -863],
        ] as [number, number, number][],
      },
    ];
    const group = createEditorRoutes(data, routes, {}, () => -870);
    const routeGroup = group.children.find((child) =>
      child.name.startsWith("editor-route-"),
    )!;
    const line = routeGroup.children.find(
      (child) => child instanceof THREE.Line,
    ) as THREE.Line;
    expect(line.geometry.getAttribute("position").count).toBe(3);
    const markers = routeGroup.children.filter(
      (child) => child instanceof THREE.Mesh,
    );
    expect(markers).toHaveLength(3);
  });
  it("renders native highway ribbons using original texture and UVs", () => {
    const scene = {
      ...data,
      roadAssets: {
        instances: [],
        sweeps: {},
        models: {},
        textures: { "7": "native" },
        unsupportedComponents: [],
        ribbons: {
          [0x017a430a]: [
            {
              component: 1,
              offset: [0, 0, 0],
              scale: [1, 1, 1],
              worldSize: [32, 16],
              texture: 7,
              uvStart: [0, 0],
              uvEnd: [1, 1],
            },
          ],
        },
      },
    } as Region3DData;
    const routes = [
      {
        id: "road",
        kind: "highway",
        vertices: [
          [0, 0, -846],
          [0, 256, -846],
        ] as [number, number, number][],
      },
    ];
    expect(
      editorRoadData(scene, routes).staticLayers?.sources[0]?.curves[0]
        ?.entryId,
    ).toBe(0x017a430a);
    const pixels = {
      "7": {
        width: 1,
        height: 1,
        data: new Uint8ClampedArray([255, 255, 255, 255]),
      } as ImageData,
    };
    const group = createEditorRoutes(scene, routes, pixels, () => -870);
    const native = group.children[0]!.children[0] as THREE.Mesh<
      THREE.BufferGeometry,
      THREE.MeshLambertMaterial
    >;
    expect(native.material.map).toBeTruthy();
    expect(native.geometry.getAttribute("uv").count).toBeGreaterThan(4);
    expect(group.children).toHaveLength(1);
  });
  it("maps compiled ground, bridge, and tunnel spans to their native EcoPath entries", () => {
    const routes = [
      {
        id: "hw-1",
        kind: "highway",
        vertices: [
          [-200, 0, -860],
          [0, 0, -860],
          [200, 0, -855],
          [400, 0, -855],
        ] as [number, number, number][],
        spans: [
          {
            entryId: 0x017a430a,
            vertices: [
              [-200, 0, -860],
              [0, 0, -860],
            ] as [number, number, number][],
          },
          {
            entryId: 0x4cb8f48e,
            vertices: [
              [0, 0, -860],
              [200, 0, -855],
            ] as [number, number, number][],
          },
          {
            entryId: 0xf77cacd0,
            vertices: [
              [200, 0, -855],
              [400, 0, -855],
            ] as [number, number, number][],
          },
        ],
      },
    ];
    const curves =
      editorRoadData(data, routes).staticLayers?.sources[0]?.curves ?? [];
    expect(curves.map((c) => c.entryId)).toEqual([
      0x017a430a, 0x4cb8f48e, 0xf77cacd0,
    ]);
  });
});
