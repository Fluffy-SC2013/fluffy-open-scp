import { onBeforeUnmount, onMounted, shallowRef } from "vue";
import { open } from "@tauri-apps/plugin-dialog";
import { tauriApi } from "@/api";
import {
  distributionApi,
  type ScmodLibrary,
  type ScmodPreview,
} from "@/api/distribution";
import { distributionChanged } from "./useDistribution";

export interface ScmodCandidate {
  path: string;
  preview?: ScmodPreview;
  error?: string;
  installed?: boolean;
  /** Set by the user; only archives declaring save-family members carry it. */
  saveDirectory?: string;
}
/** Save-bearing archives import into a save root the user names for this install. */
export const requiresSaveDirectory = (candidate: ScmodCandidate) =>
  !!candidate.preview?.manifest.files.some(
    (file) => file.target === "save-family",
  );
export const fileName = (path: string) => path.split(/[\\/]/).pop() || path;
export const scmodError = (cause: unknown) =>
  cause && typeof cause === "object" && "message" in cause
    ? String(cause.message)
    : String(cause);

export function useScmodLibrary() {
  const library = shallowRef<ScmodLibrary | null>(null);
  const loading = shallowRef(false);
  const checking = shallowRef(false);
  const installing = shallowRef("");
  const error = shallowRef("");
  const candidates = shallowRef<ScmodCandidate[]>([]);
  /** Reused for the remaining save-bearing candidates of this session. */
  const saveRoot = shallowRef("");
  let disposed = false;
  let generation = 0;
  let refreshSequence = 0;
  async function refresh() {
    const ticket = ++refreshSequence;
    loading.value = true;
    try {
      const result = await distributionApi.library();
      if (!disposed && ticket === refreshSequence) {
        library.value = result;
        error.value = "";
      }
    } catch (cause) {
      if (!disposed && ticket === refreshSequence)
        error.value = scmodError(cause);
    } finally {
      if (!disposed && ticket === refreshSequence) loading.value = false;
    }
  }
  async function acceptPaths(paths: string[]) {
    if (installing.value || checking.value) return;
    const unique = [...new Set(paths)];
    if (unique.length > 32) {
      error.value = "scmod_batch_limit";
      return;
    }
    if (!unique.length) return;
    const ticket = ++generation;
    checking.value = true;
    error.value = "";
    const archives: string[] = [];
    const failures: ScmodCandidate[] = [];
    for (const path of unique) {
      if (/\.scmod$/i.test(path)) archives.push(path);
      else {
        try {
          archives.push(...(await distributionApi.scanFolder(path)));
        } catch (cause) {
          failures.push({ path, error: scmodError(cause) });
        }
      }
      if (disposed || generation !== ticket) return;
    }
    const files = [...new Set(archives)];
    if (files.length > 32) {
      error.value = "scmod_batch_limit";
      checking.value = false;
      return;
    }
    candidates.value = [...files.map((path) => ({ path })), ...failures];
    if (!files.length && !failures.length) error.value = "scmod_folder_empty";
    for (const path of files) {
      try {
        const preview = await distributionApi.inspect(path);
        if (disposed || generation !== ticket) return;
        candidates.value = candidates.value.map((item) =>
          item.path === path
            ? {
                path,
                preview,
                ...(saveRoot.value && requiresSaveDirectory({ path, preview })
                  ? { saveDirectory: saveRoot.value }
                  : {}),
              }
            : item,
        );
      } catch (cause) {
        if (disposed || generation !== ticket) return;
        candidates.value = candidates.value.map((item) =>
          item.path === path ? { path, error: scmodError(cause) } : item,
        );
      }
    }
    if (!disposed && generation === ticket) checking.value = false;
  }
  async function pickFiles() {
    try {
      const paths = await open({
        multiple: true,
        filters: [{ name: "SCMOD", extensions: ["scmod"] }],
      });
      if (paths) await acceptPaths(Array.isArray(paths) ? paths : [paths]);
    } catch (cause) {
      error.value = scmodError(cause);
    }
  }
  async function pickFolder(title: string) {
    try {
      const folder = await tauriApi.workspace.pickDirectory(title);
      if (!folder) return;
      const paths = await distributionApi.scanFolder(folder);
      if (!paths.length) {
        error.value = "scmod_folder_empty";
        return;
      }
      await acceptPaths(paths);
    } catch (cause) {
      error.value = scmodError(cause);
    }
  }
  function setSaveDirectory(path: string, value: string) {
    candidates.value = candidates.value.map((item) =>
      item.path === path ? { ...item, saveDirectory: value } : item,
    );
    if (value.trim()) saveRoot.value = value;
  }
  async function pickSaveDirectory(path: string, title: string) {
    try {
      const selected = await tauriApi.workspace.pickDirectory(title);
      if (selected) setSaveDirectory(path, selected);
    } catch (cause) {
      error.value = scmodError(cause);
    }
  }
  async function install(candidate: ScmodCandidate) {
    const carriesSaves = requiresSaveDirectory(candidate);
    const saveDirectory = candidate.saveDirectory?.trim();
    if (
      !candidate.preview ||
      installing.value ||
      checking.value ||
      !library.value?.directory ||
      (carriesSaves && !saveDirectory)
    )
      return false;
    installing.value = candidate.path;
    error.value = "";
    try {
      if (carriesSaves && saveDirectory)
        await distributionApi.installFile(
          candidate.preview.path,
          candidate.preview.sha256,
          library.value.directory,
          saveDirectory,
        );
      else
        await distributionApi.installFile(
          candidate.preview.path,
          candidate.preview.sha256,
          library.value.directory,
        );
      if (!disposed) {
        candidates.value = candidates.value.map((item) =>
          item.path === candidate.path ? { ...item, installed: true } : item,
        );
        await refresh();
        window.dispatchEvent(new Event(distributionChanged));
      }
      return true;
    } catch (cause) {
      if (!disposed) error.value = scmodError(cause);
      return false;
    } finally {
      if (!disposed) installing.value = "";
    }
  }
  const changed = () => {
    void refresh();
  };
  onMounted(() => {
    void refresh();
    window.addEventListener(distributionChanged, changed);
  });
  onBeforeUnmount(() => {
    disposed = true;
    ++generation;
    window.removeEventListener(distributionChanged, changed);
  });
  return {
    library,
    loading,
    checking,
    installing,
    error,
    candidates,
    refresh,
    acceptPaths,
    pickFiles,
    pickFolder,
    setSaveDirectory,
    pickSaveDirectory,
    install,
  };
}
