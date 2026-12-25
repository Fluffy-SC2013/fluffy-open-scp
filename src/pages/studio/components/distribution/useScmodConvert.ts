import { computed, onBeforeUnmount, reactive, shallowRef, watch } from "vue";
import { useI18n } from "vue-i18n";
import { open } from "@tauri-apps/plugin-dialog";
import { tauriApi } from "@/api";
import {
  distributionApi,
  type ConvertResult,
  type GalleryImage,
  type LegacySource,
  type ModPresentation,
} from "@/api/distribution";
import { useToast } from "@/composables/useToast";
import { fileName, scmodError } from "./useScmodLibrary";

export interface ConvertSource extends Omit<LegacySource, "kind"> {
  kind: LegacySource["kind"] | "";
  error?: string;
}
const LEGACY = /\.(package|egb)$/i;
const IMAGE = /\.(png|jpe?g|webp)$/i;
const SEMVER = /^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$/;
const LABEL = /^[a-z][a-z0-9-]*$/;
const GALLERY_LIMIT = 32;

/** Mirrors scmod::manifest::validate_id. */
export function scmodIdError(value: string): string {
  const id = value.trim();
  if (id.length < 2 || id.length > 128 || !id.includes(".")) {
    return "distribution.convert.invalidId";
  }
  const valid = id
    .split(".")
    .every(
      (part) => LABEL.test(part) && !part.endsWith("-") && !part.includes("--"),
    );
  return valid ? "" : "distribution.convert.invalidId";
}
/** Derives a valid ID from a display name, as the installer needs a stable identity. */
export function suggestModId(name: string): string {
  const body = name
    .toLowerCase()
    .normalize("NFKD")
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/-{2,}/g, "-")
    .replace(/^-|-$/g, "");
  const label = !body ? "mod" : /^[a-z]/.test(body) ? body : `mod-${body}`;
  return `org.openscp.legacy.${label}`;
}
const localized = (zh: string, en: string) =>
  Object.fromEntries(
    [
      ["zh-CN", zh],
      ["en-US", en],
    ].filter(([, value]) => value.trim()),
  );

/**
 * Legacy `.package` / `.egb` → SCMOD. Sources are validated on arrival,
 * metadata on submit; packaging itself never deploys anything.
 */
export function useScmodConvert() {
  const { t, te } = useI18n();
  const toast = useToast();
  /** Backend reasons arrive as `convert.<reason> [detail]`; known ones are translated. */
  const reason = (detail: string) => {
    const match = /^convert\.([A-Za-z]+)(?:\s+([\s\S]*))?$/.exec(detail);
    if (!match) return detail;
    const key = `distribution.convert.${match[1]}`;
    const extra = match[2] ?? "";
    return te(key) ? t(key, { name: extra, detail: extra }) : detail;
  };
  const sources = shallowRef<ConvertSource[]>([]);
  /** Raw detail (backend reason, i18n key or text); resolved on render so language switches apply. */
  const error = shallowRef("");
  const checking = shallowRef(false);
  const building = shallowRef(false);
  const previews = shallowRef<Record<string, string>>({});
  const artwork = shallowRef<ModPresentation>({ avatar: null, gallery: [] });
  const meta = reactive({
    nameZh: "",
    nameEn: "",
    id: "",
    idTouched: false,
    version: "1.0.0",
    kind: "building",
    author: "",
    descZh: "",
    descEn: "",
    destination: "",
  });
  const message = computed(() => {
    const detail = error.value;
    if (!detail) return "";
    return /^convert\./.test(detail)
      ? reason(detail)
      : te(detail)
        ? t(detail)
        : detail;
  });
  const validSources = computed(() => sources.value.filter((s) => !s.error));
  const totalSize = computed(() =>
    validSources.value.reduce((sum, source) => sum + source.size, 0),
  );
  const issues = computed(() => ({
    sources: validSources.value.length ? "" : "distribution.convert.noSources",
    name:
      meta.nameZh.trim() || meta.nameEn.trim()
        ? ""
        : "distribution.convert.nameRequired",
    id: scmodIdError(meta.id),
    version: SEMVER.test(meta.version.trim())
      ? ""
      : "distribution.convertInvalidVersion",
  }));
  const canBuild = computed(
    () =>
      !building.value &&
      !checking.value &&
      !Object.values(issues.value).some(Boolean),
  );
  let disposed = false;
  let generation = 0;

  watch(
    () => [meta.nameZh, meta.nameEn] as const,
    ([zh, en]) => {
      if (!meta.idTouched) meta.id = suggestModId(zh || en);
    },
  );

  async function acceptPaths(paths: string[]) {
    const known = new Set(sources.value.map((source) => source.path));
    const added = [...new Set(paths)]
      .filter((path) => !known.has(path))
      .map((path): ConvertSource => ({
        path,
        name: fileName(path),
        kind: LEGACY.test(path)
          ? /\.egb$/i.test(path)
            ? ("egb" as const)
            : ("package" as const)
          : "",
        sha256: "",
        size: 0,
        ...(LEGACY.test(path) ? {} : { error: "convert.unsupportedFile" }),
      }));
    if (!added.length) return;
    sources.value = [...sources.value, ...added];
    if (!meta.nameZh && !meta.nameEn) {
      const stem = (sources.value[0]?.name ?? "").replace(LEGACY, "");
      meta.nameZh = meta.nameEn = stem;
    }
    const ticket = ++generation;
    checking.value = true;
    for (const item of added) {
      if (item.error) continue;
      try {
        const info = await distributionApi.convertInspect(item.path);
        if (disposed || ticket !== generation) return;
        sources.value = sources.value.map((source) =>
          source.path === item.path ? info : source,
        );
      } catch (cause) {
        if (disposed || ticket !== generation) return;
        sources.value = sources.value.map((source) =>
          source.path === item.path
            ? { ...source, error: scmodError(cause) }
            : source,
        );
      }
    }
    if (!disposed && ticket === generation) checking.value = false;
  }
  async function pickFiles() {
    try {
      const paths = await open({
        multiple: true,
        filters: [{ name: "SimCity", extensions: ["package", "egb"] }],
      });
      if (paths) await acceptPaths(Array.isArray(paths) ? paths : [paths]);
    } catch (cause) {
      error.value = scmodError(cause);
    }
  }
  async function pickFolder() {
    try {
      const folder = await tauriApi.workspace.pickDirectory(
        t("distribution.chooseScmodFolder"),
      );
      if (!folder) return;
      const paths = await distributionApi.convertScan(folder);
      error.value = paths.length ? "" : "distribution.convert.folderEmpty";
      await acceptPaths(paths);
    } catch (cause) {
      error.value = scmodError(cause);
    }
  }
  function remove(path: string) {
    sources.value = sources.value.filter((source) => source.path !== path);
  }
  function clear() {
    sources.value = [];
  }

  async function upload(kind: "avatar" | "gallery") {
    try {
      const selection = await open({
        multiple: kind === "gallery",
        filters: [
          {
            name: t("distribution.imageFiles"),
            extensions: ["png", "jpg", "jpeg", "webp"],
          },
        ],
      });
      if (!selection) return;
      const paths = (Array.isArray(selection) ? selection : [selection]).filter(
        (path): path is string => IMAGE.test(path),
      );
      if (
        kind === "gallery" &&
        paths.length + artwork.value.gallery.length > GALLERY_LIMIT
      ) {
        toast.warning(t("distribution.galleryLimit"));
        return;
      }
      const known = new Set(
        [
          artwork.value.avatar,
          ...artwork.value.gallery.map((g) => g.path),
        ].filter((path): path is string => !!path),
      );
      const accepted: string[] = [];
      for (const path of paths) {
        if (known.has(path)) continue;
        try {
          const image = await distributionApi.convertImage(path);
          previews.value = { ...previews.value, [path]: image.data };
          known.add(path);
          accepted.push(path);
        } catch (cause) {
          toast.error(
            t("distribution.convertFailed", {
              detail: reason(scmodError(cause)),
            }),
          );
        }
      }
      if (kind === "avatar") {
        if (accepted[0])
          artwork.value = { ...artwork.value, avatar: accepted[0] };
      } else {
        const gallery: GalleryImage[] = [
          ...artwork.value.gallery,
          ...accepted.map((path) => ({ path })),
        ];
        artwork.value = { ...artwork.value, gallery };
      }
    } catch (cause) {
      toast.error(
        t("distribution.convertFailed", { detail: reason(scmodError(cause)) }),
      );
    }
  }
  async function pickOutput() {
    try {
      const selected = await tauriApi.workspace.pickDirectory(
        t("distribution.convertChooseOutput"),
      );
      if (selected) meta.destination = selected;
    } catch (cause) {
      error.value = scmodError(cause);
    }
  }
  async function build(): Promise<ConvertResult | null> {
    if (!canBuild.value) return null;
    building.value = true;
    error.value = "";
    try {
      return await distributionApi.convertBuild({
        sources: validSources.value.map((source) => source.path),
        id: meta.id.trim(),
        version: meta.version.trim(),
        name: localized(meta.nameZh, meta.nameEn),
        description: localized(meta.descZh, meta.descEn),
        authors: meta.author
          .split(/[,，;]/)
          .map((a) => a.trim())
          .filter(Boolean),
        kind: meta.kind,
        avatar: artwork.value.avatar,
        gallery: artwork.value.gallery,
        destination: meta.destination.trim(),
      });
    } catch (cause) {
      error.value = scmodError(cause);
      return null;
    } finally {
      building.value = false;
    }
  }
  onBeforeUnmount(() => {
    disposed = true;
    ++generation;
  });
  return {
    sources,
    validSources,
    totalSize,
    checking,
    building,
    error,
    previews,
    artwork,
    meta,
    issues,
    canBuild,
    message,
    reason,
    acceptPaths,
    pickFiles,
    pickFolder,
    remove,
    clear,
    upload,
    pickOutput,
    build,
  };
}
