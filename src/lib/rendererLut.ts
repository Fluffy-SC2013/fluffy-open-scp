import type { Material, Mesh, Object3D, Texture, WebGLRenderer } from "three";

// Three r185 binds a module-wide DFG_LUT to standard/physical materials.
// Each upload adds a dispose listener holding the renderer and its canvas.
// Keep the lookup texture available even if the last lit mesh is removed
// before the viewport closes. Never keep the mesh or material here.
const lookup = new WeakMap<WebGLRenderer, Texture>();

export function rememberRendererLut(renderer: WebGLRenderer, root: Object3D): void {
  if (lookup.has(renderer)) return;
  function find(material: Material) {
    if (!renderer.properties.has(material)) return;
    const properties = renderer.properties.get(material) as {
      uniforms?: { dfgLUT?: { value?: Texture } };
    };
    const texture = properties.uniforms?.dfgLUT?.value;
    if (texture?.name === "DFG_LUT") lookup.set(renderer, texture);
  }
  root.traverse(child => {
    if (lookup.has(renderer)) return;
    const material = (child as Mesh).material;
    if (Array.isArray(material)) material.forEach(find);
    else if (material) find(material);
  });
}

export function releaseRendererLut(renderer: WebGLRenderer): void {
  const texture = lookup.get(renderer);
  lookup.delete(renderer);
  // Dispose while the WebGL properties still exist. Three retains the CPU
  // lookup data and uploads it again on the next draw in any surviving view.
  if (texture && renderer.properties.has(texture)) texture.dispose();
}
