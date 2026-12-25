import * as THREE from "three";
import { describe, expect, it } from "vitest";
import { routeBoundaryPoint } from "./map-route-boundary";

describe("route clicks outside terrain", () => {
  it("projects onto the nearest edge, including corners and negative Y scene axes", () => {
    const at = (x: number, y: number) =>
      new THREE.Ray(new THREE.Vector3(x, 100, -y), new THREE.Vector3(0, -1, 0));
    expect(routeBoundaryPoint(at(130, 20), [-100, -100], 200, 0)).toEqual([
      100, 20,
    ]);
    expect(routeBoundaryPoint(at(-130, -120), [-100, -100], 200, 0)).toEqual([
      -100, -100,
    ]);
    expect(routeBoundaryPoint(at(20, 150), [-100, -100], 200, -50)).toEqual([
      20, 100,
    ]);
    expect(routeBoundaryPoint(at(90, 20), [-100, -100], 200, 0)).toEqual([
      100, 20,
    ]);
    expect(
      routeBoundaryPoint(
        new THREE.Ray(new THREE.Vector3(0, 100, 0), new THREE.Vector3(1, 0, 0)),
        [-100, -100],
        200,
        0,
      ),
    ).toBeNull();
  });
});
