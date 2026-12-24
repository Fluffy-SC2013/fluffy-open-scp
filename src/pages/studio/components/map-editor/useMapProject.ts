import {
  computed,
  onBeforeUnmount,
  ref,
  shallowRef,
  watch,
  type Ref,
} from "vue";
import { invoke } from "@tauri-apps/api/core";
import type { Region3DData } from "@/lib/region-map";
import {
  clone,
  calibrateGray,
  normalizeImportedTerrain,
  defaultProcessing,
  type MapDraft,
  type MapProjectState,
  type MapRecipe,
} from "./mapProject";

export function flowErrorMessage(cause: unknown): string {
  if (cause && typeof cause === "object" && "message" in cause)
    return flowErrorMessage(cause.message);
  if (typeof cause === "string") {
    try {
      const parsed: unknown = JSON.parse(cause);
      if (parsed && typeof parsed === "object") return flowErrorMessage(parsed);
    } catch {
      /* Plain error text. */
    }
    return cause;
  }
  return String(cause);
}
export function useMapProject(project: Ref<string>) {
  const state = shallowRef<MapProjectState | null>(null);
  const draft = ref<MapDraft>();
  const recipe = ref<MapRecipe>();
  const metadata = ref({
    name: "",
    version: "0.1.0",
    author: "",
    description: "",
  });
  const editingRoute = shallowRef<string>();
  const renderedDraft = shallowRef<MapDraft>();
  const preview = shallowRef<Region3DData | null>(null);
  const busy = shallowRef(false),
    previewBusy = shallowRef(false),
    error = shallowRef("");
  const baseline = shallowRef("");
  const snapshot = computed(() =>
    JSON.stringify({
      draft: draft.value,
      recipe: recipe.value,
      metadata: metadata.value,
    }),
  );
  const dirty = computed(
    () => !!draft.value && snapshot.value !== baseline.value,
  );
  let generation = 0,
    previewGeneration = 0;
  function action<T>(name: string, payload = {}) {
    return invoke<T>("code_flow", {
      request: { project: project.value, action: name, payload },
    });
  }
  function apply(value: MapProjectState) {
    state.value = value;
    draft.value = clone(value.draft);
    recipe.value = clone(value.recipe);
    for (const key of ["name", "version", "author", "description"] as const)
      metadata.value[key] = String(value.manifest[key] ?? "");
    baseline.value = snapshot.value;
  }
  async function load() {
    const token = ++generation;
    busy.value = true;
    error.value = "";
    preview.value = null;
    renderedDraft.value = undefined;
    draft.value = undefined;
    state.value = null;
    try {
      const value = await action<MapProjectState>("map-editor-open");
      if (token === generation) apply(value);
    } catch (cause) {
      if (token === generation) error.value = flowErrorMessage(cause);
    } finally {
      if (token === generation) busy.value = false;
    }
  }
  /** Persists the draft. A clean document is a successful no-op, so callers may always save. */
  async function save() {
    if (!state.value || !draft.value || busy.value) return false;
    if (!dirty.value) return true;
    busy.value = true;
    error.value = "";
    const token = generation,
      captured = snapshot.value;
    try {
      const result = await action<MapProjectState>("map-editor-save", {
        revision: state.value.revision,
        draft: clone(draft.value),
        recipe: clone(recipe.value),
        metadata: clone(metadata.value),
      });
      if (token !== generation) return false;
      if (captured === snapshot.value) apply(result);
      else {
        state.value = result;
        baseline.value = captured;
      }
      return true;
    } catch (cause) {
      if (token === generation) error.value = flowErrorMessage(cause);
      return false;
    } finally {
      if (token === generation) busy.value = false;
    }
  }
  async function render() {
    if (!draft.value) return;
    const token = ++previewGeneration,
      current = generation;
    previewBusy.value = true;
    error.value = "";
    try {
      const input = clone(draft.value);
      const result = await action<Region3DData>("map-editor-preview", { draft: input });
      if (token === previewGeneration && current === generation) {
        renderedDraft.value = input;
        preview.value = result;
      }
    } catch (cause) {
      if (token === previewGeneration && current === generation) {
        preview.value = null;
        error.value = flowErrorMessage(cause);
      }
    } finally {
      if (token === previewGeneration && current === generation)
        previewBusy.value = false;
    }
  }
  async function importHeight(path: string) {
    const token = generation;
    try {
      const result = await action<{
        asset: string;
        peakMeters?: number;
        blackCoast?: boolean;
        lakeCutoff?: number | null;
      }>("map-editor-import", {
        path,
      });
      if (token === generation && draft.value) {
        const next = clone(draft.value);
        next.generation.asset = result.asset;
        next.generation.mode = "grayscale";
        next.generation.nativeHeights = true;
        next.generation.realistic = undefined;
        next.generation.noise = undefined;
        next.generation.processing ??= defaultProcessing();
        next.generation.grayView = undefined;
        // This export suffix is a vertical range hint, never a ground distance.
        const relief = Number(/heightmaps_.*_(\d+(?:\.\d+)?)m\.png$/i.exec(path)?.[1]);
        const imported =
          (result.blackCoast || result.lakeCutoff != null) && relief >= 1 && relief <= 10000
            ? calibrateGray(next, relief, result.lakeCutoff)
            : result.peakMeters == null
            ? next
            : normalizeImportedTerrain(next, result.peakMeters);
        // The legacy importer multiplied depth by six. A disabled coast step
        // must leave the new source untouched unless manually scaled.
        imported.generation.reliefScale = 1;
        draft.value = imported;
      }
    } catch (cause) {
      if (token === generation) error.value = flowErrorMessage(cause);
    }
  }
  watch(project, load, { immediate: true });
  watch(
    [draft, editingRoute],
    (_, __, onCleanup) => {
      ++previewGeneration;
      previewBusy.value = false;
      const previous = renderedDraft.value;
      const next = draft.value;
      if (!next) return;
      // Keep the last terrain while sketching. Terrain and exit changes still
      // require a full preview, as does leaving the route tool with edits.
      if (previous && preview.value) {
        const input = editingRoute.value
          ? { ...next, routes: previous.routes }
          : next;
        if (JSON.stringify(input) === JSON.stringify(previous)) return;
      }
      previewBusy.value = true;
      const timer = setTimeout(() => void render(), 180);
      onCleanup(() => clearTimeout(timer));
    },
    { deep: true },
  );
  onBeforeUnmount(() => {
    generation++;
    previewGeneration++;
  });
  return {
    state,
    draft,
    recipe,
    metadata,
    preview,
    editingRoute,
    renderedDraft,
    busy,
    previewBusy,
    error,
    dirty,
    save,
    load,
    render,
    importHeight,
  };
}
export type MapProjectEditor = ReturnType<typeof useMapProject>;
