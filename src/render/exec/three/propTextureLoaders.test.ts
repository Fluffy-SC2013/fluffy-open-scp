import * as THREE from "three";
import { expect, it, vi } from "vitest";
import { propTextureLoaders } from "./propTextureLoaders";

it("releases private prop URLs as each loader finishes, including failed images", () => {
  const revoke = vi.spyOn(URL, "revokeObjectURL").mockImplementation(() => {});
  try {
    const adapter = propTextureLoaders(THREE);
    const textures = new adapter.TextureLoader().manager;
    const bitmaps = new adapter.ImageBitmapLoader().manager;
    expect(textures).not.toBe(THREE.DefaultLoadingManager);
    expect(bitmaps).toBe(textures);
    textures.itemStart("blob:diffuse");
    bitmaps.itemStart("blob:tint");
    bitmaps.itemError("blob:tint");
    bitmaps.itemEnd("blob:tint");
    expect(revoke).toHaveBeenCalledExactlyOnceWith("blob:tint");
    textures.itemEnd("blob:diffuse");
    textures.itemStart("data:image/png;base64,abc");
    textures.itemEnd("data:image/png;base64,abc");
    expect(revoke.mock.calls).toEqual([["blob:tint"], ["blob:diffuse"]]);
  } finally {
    revoke.mockRestore();
  }
});
