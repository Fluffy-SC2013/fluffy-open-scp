import { shallowRef, watch, type Ref } from "vue";
import { isTauri, tauriApi } from "@/api";
import type { EditorPackageScope } from "@/composables/useEditorPackages";

/** 游戏共享 Lot 地表图集（4×4 格，PNG base64）；成功读取后跨编辑器复用。 */
const scopes = new WeakMap<EditorPackageScope, {
  key: string;
  request: Promise<string | null>;
}>();

export function useLotAtlas(packages: EditorPackageScope, enabled: Ref<boolean>) {
  const atlasPng = shallowRef<string | null>(null);
  watch(() => enabled.value && !packages.loading
    ? JSON.stringify([packages.directory, ...packages.opened.map(({ package: pkg }) => pkg.packageId)])
    : null,
  (key, _, onCleanup) => {
    atlasPng.value = null;
    if (!key || !isTauri() || typeof tauriApi.raster.readLotPreviewAtlases !== "function") return;
    let active = true;
    onCleanup(() => { active = false; });
    let entry = scopes.get(packages);
    if (entry?.key !== key) {
      const request = tauriApi.raster.readLotPreviewAtlases()
        .then(value => value?.lotSurfacePng || null)
        .catch(() => null);
      entry = { key, request };
      scopes.set(packages, entry);
    }
    void entry.request.then(png => {
      if (!png && scopes.get(packages) === entry) scopes.delete(packages);
      if (active) atlasPng.value = png;
    });
  }, { immediate: true });
  return atlasPng;
}

// Keep just one 4x4 sheet. Length and PNG header alone do not identify its pixels.
function decodeSheet(atlas: string) {
  const image = new Promise<HTMLImageElement | null>(resolve => {
    const img = new Image();
    img.onload = () => resolve(img);
    img.onerror = () => resolve(null);
    img.src = `data:image/png;base64,${atlas}`;
  });
  return {
    atlas, image,
    urls: new Map<number, Promise<string | null>>(),
    pixels: new Map<number, Promise<ImageData | null>>(),
  };
}
let sheet: ReturnType<typeof decodeSheet> | undefined;

function cell<T>(
  atlas: string,
  index: number,
  cache: (sheet: ReturnType<typeof decodeSheet>) => Map<number, Promise<T | null>>,
  read: (context: CanvasRenderingContext2D) => T,
): Promise<T | null> {
  if (!Number.isInteger(index) || index < 0 || index >= 16) return Promise.resolve(null);
  if (sheet?.atlas !== atlas) sheet = decodeSheet(atlas);
  const current = sheet;
  const cells = cache(current);
  const cached = cells.get(index);
  if (cached) return cached;
  const result = current.image.then(image => {
    if (!image) return null;
    const canvas = document.createElement("canvas");
    const width = canvas.width = Math.floor(image.naturalWidth / 4);
    const height = canvas.height = Math.floor(image.naturalHeight / 4);
    const context = canvas.getContext("2d");
    if (!context || !width || !height) return null;
    context.drawImage(image, (index % 4) * width, Math.floor(index / 4) * height,
      width, height, 0, 0, width, height);
    return read(context);
  }).catch(() => null);
  cells.set(index, result);
  void result.then(value => {
    if (value === null && sheet === current) sheet = undefined;
  });
  return result;
}

export function atlasCellDataUrl(atlas: string, index: number): Promise<string | null> {
  return cell(atlas, index, sheet => sheet.urls, context => context.canvas.toDataURL("image/png"));
}

export function atlasCellImageData(atlas: string, index: number): Promise<ImageData | null> {
  return cell(atlas, index, sheet => sheet.pixels, context =>
    context.getImageData(0, 0, context.canvas.width, context.canvas.height));
}

/** LotPatternGrid 同款雪碧图定位：显示图集第 index 格。 */
export function atlasCellStyle(atlas: string | null, index: number) {
  if (!atlas) return undefined;
  return {
    backgroundImage: `url(data:image/png;base64,${atlas})`,
    backgroundPosition: `${(index % 4) * 33.333333}% ${Math.floor(index / 4) * 33.333333}%`,
    backgroundSize: "400% 400%",
  };
}
