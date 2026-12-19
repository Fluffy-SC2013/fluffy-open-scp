import { BoxGeometry, Vector3, Quaternion } from "three";
import { describe, it, expect } from "vitest";
import { planLights, type LightInput } from "./structureLights";
import { rowMajor12ToTrs } from "@/render/resolve/transform";
import {
  schemaUnitJson,
  unitsFromSchema,
} from "@/pages/packages/components/property-editor/peSchemaDoc";
import {
  restoreSceneLightControls,
  writeSceneLightControls,
} from "./blendSceneProjection";

function box(x: number, y: number, z: number, w: number, d: number, h: number) {
  const geometry = new BoxGeometry(w, d, h).translate(x, y, z).toNonIndexed();
  return [...geometry.attributes.position.array];
}
function input(...parts: number[][]): LightInput {
  return {
    triangles: new Float32Array(parts.flat()),
    lights: [],
    task: "add",
    size: [160, 160],
    center: [0, 0],
  };
}
const wall = box(0, 0, 12, 40, 18, 24);
const canopy = box(0, -12, 5, 14, 6, 0.3);
const arcade = box(0, -12, 5, 40, 6, 0.3);
describe("structure lighting", () => {
  // openscp-asset-plugin/concept/check_studio.py:14–25
  it.each([0, 37, 90, 137])(
    "aligns stacked recesses at %i degrees without lighting convex towers",
    (angle) => {
      const coords = [
        [-20, -15],
        [-8, -15],
        [-8, -3],
        [8, -3],
        [8, -15],
        [20, -15],
        [20, 15],
        [-20, 15],
      ];
      const vertices: number[] = [];
      const point = (i: number, z: number) =>
        new Vector3(
          coords[i % coords.length][0],
          coords[i % coords.length][1],
          z,
        )
          .applyAxisAngle(new Vector3(0, 0, 1), (angle * Math.PI) / 180)
          .add(new Vector3(28, -15, 7))
          .toArray();
      for (let i = 0; i < coords.length; i++)
        vertices.push(
          ...point(i, 0),
          ...point(i + 1, 0),
          ...point(i, 36),
          ...point(i, 36),
          ...point(i + 1, 0),
          ...point(i + 1, 36),
        );
      const scene = input(vertices);
      const { added } = planLights(scene);
      expect(added).toHaveLength(1);
      expect(added[0]).toMatchObject({
        lightType: "Line",
        length: 32,
        outerRadius: 7.5,
        cullDistance: "Max",
      });
      expect(added[0].transform!.matrix.slice(3, 6)).toEqual([0, 0, 1]);
      expect(planLights({ ...scene, lights: added }).added).toHaveLength(0);
      expect(planLights(input(wall)).added).toHaveLength(0);
    },
  );
  it("uses warm downlights, leaves manual lights alone and stays inside the lot", () => {
    const scene = input(wall, canopy);
    const { added } = planLights(scene);
    expect(added).toHaveLength(2);
    for (const light of added) {
      expect(light).toMatchObject({
        lightType: "Spot",
        length: 8.0668,
        diffuse: 5.3182,
        innerRadius: 1.5381,
      });
      const trs = rowMajor12ToTrs(light.transform!.matrix)!;
      const dir = new Vector3(0, 1, 0).applyQuaternion(
        new Quaternion(...trs.quaternion),
      );
      expect(dir.z).toBeCloseTo(-1);
    }
    expect(planLights({ ...scene, lights: added }).added).toHaveLength(0);
    expect(planLights({ ...scene, size: [8, 8] }).added).toHaveLength(0);
  });
  it("segments long covered walls and round trips light controls", () => {
    const { added } = planLights(input(wall, arcade));
    expect(added.length).toBeGreaterThan(0);
    expect(
      added.every((l) => l.lightType === "Line" && l.length! <= 36.6299),
    ).toBe(true);
    const doc = {
      $schema: "openscp.lot-asset/1",
      units: added.map((u) => schemaUnitJson(u)),
    };
    writeSceneLightControls(doc, added);
    const restored = unitsFromSchema(doc);
    restoreSceneLightControls(doc, restored);
    expect(restored[0]).toMatchObject({
      lightType: "Line",
      specular: 0.9599,
      outerRadius: 9.3985,
      transform: added[0].transform,
    });
  });
  it("uses a point for one slice", () => {
    const scene = input(
      box(0, 3, 2, 40, 10, 4),
      box(-15, -6, 2, 10, 8, 4),
      box(15, -6, 2, 10, 8, 4),
    );
    expect(planLights(scene).added.map((u) => u.lightType)).toEqual(["Point"]);
  });
  it("balances overlapping lamps once without replacing the user's color or pose", () => {
    const scene = input(wall, canopy);
    const [lamp] = planLights(scene).added;
    const lights = [lamp, { ...lamp, index: 7 }];
    const { changes } = planLights({ ...scene, task: "tune", lights });
    expect(changes).toHaveLength(2);
    expect(changes[0].patch.diffuse).toBeCloseTo(5.3182 / 2);
    expect(changes[0].patch).not.toHaveProperty("transform");
    expect(changes[0].patch).not.toHaveProperty("color");
    const tuned = lights.map((l, i) => ({ ...l, ...changes[i].patch }));
    expect(
      planLights({ ...scene, task: "tune", lights: tuned }).changes,
    ).toEqual([]);
  });
});
