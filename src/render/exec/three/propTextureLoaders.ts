import type * as Three from "three";

const adapters = new WeakMap<typeof Three, typeof Three>();

/** The prop factories create private blob URLs for each decode. Their cached
 * textures need only the decoded image. LoadingManager reports itemEnd on
 * both success and failure, including parallel loads that finish out of order. */
export function propTextureLoaders(three: typeof Three): typeof Three {
  const existing = adapters.get(three);
  if (existing) return existing;
  const manager = new three.LoadingManager();
  manager.onProgress = (url) => {
    if (url.startsWith("blob:")) URL.revokeObjectURL(url);
  };
  // Scope the manager to prop and tree loaders. Other viewers own their URLs.
  class TextureLoader extends three.TextureLoader {
    constructor(owner = manager) { super(owner); }
  }
  class ImageBitmapLoader extends three.ImageBitmapLoader {
    constructor(owner = manager) { super(owner); }
  }
  const adapter: typeof Three = Object.create(three, {
    TextureLoader: { value: TextureLoader },
    ImageBitmapLoader: { value: ImageBitmapLoader },
  });
  adapters.set(three, adapter);
  return adapter;
}
