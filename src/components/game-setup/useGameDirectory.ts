import { clearGameAssets } from "@/lib/game-assets";
import { computed, onScopeDispose, shallowRef } from "vue";
import { isTauri, tauriApi } from "@/api";
import type { SettingsStatus } from "@/api/tauri";
import { directoryErrorKey } from "@/lib/directoryError";
import { gameDirectoryCandidates, gameDirectoryContext } from "./gameDirectory";
import type { GameDirectoryStatus } from "@/api/tauri";

/** Native settings stay authoritative. Discovering candidates never switches an instance. */
export function useGameDirectory() {
  const settings = shallowRef<SettingsStatus | null>(null);
  const candidates = shallowRef<GameDirectoryStatus[]>([]);
  const busy = shallowRef(false);
  const error = shallowRef("");
  const scanFailed = shallowRef(false);
  const saved = shallowRef(false);
  let generation = 0;
  onScopeDispose(() => { generation++; });
  const context = computed(() => gameDirectoryContext(settings.value));

  async function refresh() {
    if (!isTauri() || busy.value) return;
    const ticket = ++generation;
    busy.value = true;
    error.value = "";
    saved.value = false;
    const [current, detected] = await Promise.allSettled([
      tauriApi.settings.get(), tauriApi.settings.detectGameDirectory(),
    ]);
    if (ticket !== generation) return;
    if (current.status === "fulfilled") settings.value = current.value;
    else error.value = directoryErrorKey(current.reason);
    scanFailed.value = detected.status === "rejected";
    if (detected.status === "fulfilled") candidates.value = gameDirectoryCandidates(detected.value.candidates);
    busy.value = false;
  }

  async function select(path: string) {
    if (!path.trim() || busy.value || !isTauri()) return false;
    const ticket = ++generation;
    busy.value = true;
    error.value = "";
    saved.value = false;
    try {
      const result = await tauriApi.settings.setGameDirectory(path.trim());
      clearGameAssets();
      if (ticket !== generation) return false;
      settings.value = result;
      saved.value = true;
      return true;
    } catch (cause) {
      if (ticket === generation) error.value = directoryErrorKey(cause);
      return false;
    } finally {
      if (ticket === generation) busy.value = false;
    }
  }

  async function choose(title: string) {
    if (busy.value || !isTauri()) return;
    // Lock while the picker is open too, so two competing selections cannot race.
    const ticket = ++generation;
    busy.value = true;
    error.value = "";
    saved.value = false;
    let path: string | null = null;
    try { path = await tauriApi.workspace.pickDirectory(title); }
    catch (cause) { if (ticket === generation) error.value = directoryErrorKey(cause); }
    finally { if (ticket === generation) busy.value = false; }
    if (ticket === generation && path) await select(path);
  }
  return { context, candidates, busy, error, scanFailed, saved, refresh, select, choose };
}
