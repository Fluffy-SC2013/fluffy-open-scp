import { describe, expect, it } from "vitest";
import { BoxGeometry, DoubleSide, Group, Mesh, MeshBasicMaterial, PerspectiveCamera, Raycaster, Vector2, Vector3 } from "three";
import { pickSurface, surfaceOrigin } from "./decalSurface";

describe("decal surface placement", () => {
  const world = new Group();
  world.rotation.x = -Math.PI / 2;
  world.position.set(4, 2, -3);
  const model = new Group();
  world.add(model);
  model.rotation.z = Math.PI / 2;
  model.scale.set(2, 1, 3);
  model.position.set(1, 2, 0);
  const wall = new Mesh(new BoxGeometry(2, 4, 2), new MeshBasicMaterial({ side: DoubleSide }));
  wall.position.z = 1;
  model.add(wall);
  function pick(from: Vector3) {
    const camera = new PerspectiveCamera();
    camera.position.copy(world.localToWorld(from));
    camera.lookAt(world.localToWorld(new Vector3(1, 2, 3)));
    return pickSurface(new Raycaster(), camera, new Vector2(), world, model);
  }
  it("returns the front triangle in lot coordinates and centers the projector", () => {
    const hit = pick(new Vector3(1, -10, 3))!;
    expect(hit.point[0]).toBeCloseTo(1);
    expect(hit.point[1]).toBeCloseTo(0);
    expect(hit.point[2]).toBeCloseTo(3);
    expect(hit.inward[1]).toBeCloseTo(1);
    expect(hit.basis[0]).toBeCloseTo(-1);
    expect(hit.basis[5]).toBeCloseTo(1);
    expect(surfaceOrigin(hit, 2, 0.5, false)[1]).toBeCloseTo(-0.5);
    expect(surfaceOrigin(hit, 2, 0.5, true)[1]).toBeCloseTo(-0.51);
  });
  it("keeps a valid roof basis and ignores hidden model groups", () => {
    const roof = pick(new Vector3(1, 2, 20))!;
    expect(roof.point[2]).toBeCloseTo(6);
    expect(roof.basis[8]).toBeCloseTo(-1);
    expect(Math.hypot(...roof.basis.slice(0, 3))).toBeCloseTo(1);
    model.visible = false;
    expect(pick(new Vector3(1, -10, 3))).toBeNull();
    model.visible = true;
  });
});
