import { expect, it, vi } from "vitest";
import { Group, Mesh, MeshStandardMaterial, Texture, type WebGLRenderer } from "three";
import { rememberRendererLut, releaseRendererLut } from "./rendererLut";

it("releases the renderer lookup even after the last physical mesh has left the scene", () => {
  const properties = new WeakMap<object, unknown>();
  const renderer = { properties } as unknown as WebGLRenderer;
  const lut = new Texture();
  lut.name = "DFG_LUT";
  const dispose = vi.spyOn(lut, "dispose");
  const material = new MeshStandardMaterial();
  const group = new Group().add(new Mesh(undefined, [new MeshStandardMaterial(), material]));
  properties.set(material, { uniforms: { dfgLUT: { value: lut } } });
  properties.set(lut, {});
  rememberRendererLut(renderer, group);
  group.clear();
  properties.delete(material);
  expect(dispose).not.toHaveBeenCalled();
  releaseRendererLut(renderer);
  releaseRendererLut(renderer);
  expect(dispose).toHaveBeenCalledOnce();
});

it("leaves user textures and materials that never reached the renderer alone", () => {
  const properties = new WeakMap<object, unknown>();
  const renderer = { properties } as unknown as WebGLRenderer;
  const texture = new Texture();
  const dispose = vi.spyOn(texture, "dispose");
  const material = new MeshStandardMaterial();
  properties.set(material, { uniforms: { dfgLUT: { value: texture } } });
  properties.set(texture, {});
  rememberRendererLut(renderer, new Group().add(new Mesh(), new Mesh(undefined, material)));
  releaseRendererLut(renderer);
  expect(dispose).not.toHaveBeenCalled();
});
