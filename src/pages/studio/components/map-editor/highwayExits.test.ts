import { expect, it } from "vitest";
import {
  createEditorRoutes,
  editorRoadData,
  type EditorRoute,
} from "@/components/map/map-editor-routes";
import type { Region3DData } from "@/lib/region-map";
import { exitPreviews } from "./highwayExits";

it.each(["left", "right"] as const)(
  "replaces the highway with the retail junction and %s approach",
  (side) => {
    const road: EditorRoute = {
      id: "h",
      kind: "highway",
      vertices: [
        [-512, 0, 20],
        [512, 0, 20],
      ],
    };
    const exits = exitPreviews(
      [road],
      [{ routeId: "h", cityUid: "1", fraction: 0.5, side }],
      [{ uid: "1", x: 0, y: 0, size: 2048, nameZh: "", nameEn: "" }],
    );
    const routes = [road, ...exits];
    const data: Region3DData = {
      heightPngBase64: "",
      groundPngBase64: "",
      waterZ: -870,
      heightDiv: 32,
      heightBias: -1024,
      desert: false,
      displayName: null,
      displayNameEn: null,
      plots: [],
      brushes: [],
      size: 128,
      metersPerPixel: 16,
      originWorld: [-1024, -1024],
      roadAssets: {
        instances: [],
        interchange: { property: 0x30360939, model: 1, scale: 1 },
        textures: {},
        sweeps: {},
        ribbons: {},
        unsupportedComponents: [],
        models: {
          1: {
            id: 1,
            positions: [0, 0, 0, 1, 0, 0, 0, 1, 0],
            normals: [0, 0, 1, 0, 0, 1, 0, 0, 1],
            uvs: [0, 0, 1, 0, 0, 1],
            indices: [0, 1, 2],
            diffusePngBase64: "",
          },
        },
      },
    };
    const scene = editorRoadData(data, routes, () => 24);
    const sign = side === "left" ? 1 : -1;
    expect(scene.roadAssets!.instances[0]!.position).toEqual([
      0,
      88 * sign,
      20,
    ]);
    const curves = scene.staticLayers!.sources[0]!.curves;
    expect(curves).toHaveLength(3);
    expect(curves[0]!.controls[3]).toEqual([-128, 0, 20]);
    expect(curves[1]!.controls[0]).toEqual([128, 0, 20]);
    expect(curves[2]!.entryId).toBe(0x6f3f4505);
    expect(curves[2]!.controls[3]).toEqual([0, 282 * sign, 24]);
    // A compiled curved highway already includes the rigid sockets. Slight f32
    // drift must not leave a tiny extra chord between each socket and the model.
    const fitted: EditorRoute = {
      ...road,
      spans: [{
        entryId: 0x017a430a,
        vertices: [
          [-512, 40, 28], [-160, 0, 20], [-128.001, 0, 20],
          [128.001, 0, 20], [160, 0, 20], [512, 40, 28],
        ],
      }],
    };
    const joined = editorRoadData(data, [fitted, ...exits]).staticLayers!.sources[0]!.curves;
    expect(joined).toHaveLength(5);
    expect(joined[1]!.controls[0]).toEqual([-160, 0, 20]);
    expect(joined[1]!.controls[3]).toEqual([-128, 0, 20]);
    expect(joined[2]!.controls[0]).toEqual([128, 0, 20]);
    expect(joined[2]!.controls[3]).toEqual([160, 0, 20]);
    const pixel = {
      width: 1,
      height: 1,
      data: new Uint8ClampedArray(4),
    } as ImageData;
    const group = createEditorRoutes(
      data,
      routes,
      { "model:1": pixel },
      () => 24,
    );
    expect(group.getObjectByName("regional-junction-30360939")).toBeDefined();
    expect(group.getObjectByName("editor-route-exit-0")).toBeUndefined();
    expect(
      createEditorRoutes(data, routes, {}, () => 24).getObjectByName(
        "editor-route-exit-0",
      ),
    ).toBeDefined();
  },
);
