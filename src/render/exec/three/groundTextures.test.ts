import { afterEach, expect, it, vi } from "vitest";
import * as THREE from "three";
const mock = vi.hoisted(() => ({ compose: vi.fn() }));
vi.mock("@/pages/packages/components/property-editor/refinedGround", () => ({
  composeRefinedGround: mock.compose,
}));
import {
  applyGroundTextures,
  releaseGroundTextureCache,
} from "./groundTextures";
afterEach(() => {
  releaseGroundTextureCache();
  vi.restoreAllMocks();
  mock.compose.mockReset();
});

function flat(maskPng: string) {
  const ground = new THREE.Group();
  ground.add(new THREE.Mesh(new THREE.PlaneGeometry(), new THREE.MeshBasicMaterial()));
  return applyGroundTextures({
    THREE, ground, maskPng, refined: false, lotColors: [], baseTileIndex: 0, isStale: () => false,
  });
}

it("bounds decoded ground textures and releases each evicted image once", async () => {
  const dispose = vi.fn();
  const read = vi.spyOn(THREE.TextureLoader.prototype, "loadAsync").mockImplementation(async () => {
    const texture = new THREE.Texture(new Image());
    texture.addEventListener("dispose", dispose);
    return texture;
  });
  for (let i = 0; i < 30; i++) await Promise.all([flat(String(i)), flat(String(i))]);
  expect(read).toHaveBeenCalledTimes(30);
  expect(dispose).toHaveBeenCalledTimes(26);
  await flat("29");
  expect(read).toHaveBeenCalledTimes(30);
  releaseGroundTextureCache();
  expect(dispose).toHaveBeenCalledTimes(30);
});

it("discards late decodes without deleting a new request for the same mask", async () => {
  let complete!: (texture: THREE.Texture<HTMLImageElement>) => void;
  const read = vi.spyOn(THREE.TextureLoader.prototype, "loadAsync")
    .mockReturnValueOnce(new Promise(resolve => { complete = resolve; }))
    .mockResolvedValue(new THREE.Texture(new Image()));
  const old = flat("mask");
  releaseGroundTextureCache();
  await flat("mask");
  const late = new THREE.Texture(new Image());
  const dispose = vi.spyOn(late, "dispose");
  complete(late);
  await old;
  await flat("mask");
  expect(dispose).toHaveBeenCalledOnce();
  expect(read).toHaveBeenCalledTimes(2);
});
it("shares an in-flight refined composition across rebuilds", async () => {
  vi.spyOn(THREE.TextureLoader.prototype, "loadAsync").mockResolvedValue(
    new THREE.Texture({ width: 1, height: 1 } as HTMLImageElement),
  );
  let finish!: (value: {
    albedo: THREE.Texture;
    normal: THREE.Texture;
  }) => void;
  mock.compose.mockImplementation(
    () =>
      new Promise((resolve) => {
        finish = resolve;
      }),
  );
  const ground = new THREE.Group(),
    material = new THREE.MeshBasicMaterial(),
    fill = new THREE.Mesh(new THREE.PlaneGeometry(), material);
  ground.add(fill);
  const options = {
    THREE,
    ground,
    maskPng: "mask",
    refined: true,
    lotColors: [[1, 2, 3, 0]] as [number, number, number, number][],
    baseTileIndex: 1,
    isStale: () => false,
  };
  let stale = false;
  const first = applyGroundTextures({ ...options, isStale: () => stale });
  await vi.waitFor(() => expect(mock.compose).toHaveBeenCalledOnce());
  expect(fill.material).toBe(material);
  stale = true;
  const render = applyGroundTextures(options);
  await Promise.resolve();
  expect(mock.compose).toHaveBeenCalledOnce();
  finish({ albedo: new THREE.Texture(), normal: new THREE.Texture() });
  await Promise.all([first, render]);
  expect(fill.material).toBeInstanceOf(THREE.MeshPhongMaterial);
});
