import type { GameDirectoryStatus, SettingsStatus } from "@/api/tauri";

export function usableGameDirectory(value?: GameDirectoryStatus): boolean {
  return Boolean(value?.isDirectory && value.accessible && value.hasPackageMarker);
}

/** Deduplicate display candidates, without changing the path passed to the native validator. */
export function gameDirectoryCandidates(values: readonly GameDirectoryStatus[]) {
  const seen = new Set<string>();
  return values.filter(value => {
    if (!usableGameDirectory(value)) return false;
    const key = value.path.replace(/^\\\\\?\\/, "").replaceAll("\\", "/").replace(/\/+$/, "").toLowerCase();
    if (!value.path || seen.has(key)) return false;
    seen.add(key);
    return true;
  });
}

export function gameDirectoryContext(settings: SettingsStatus | null) {
  return {
    path: settings?.gameDataPath ?? "",
    ready: Boolean(settings?.gameDataPath) && usableGameDirectory(settings?.gameDirectory),
  };
}
