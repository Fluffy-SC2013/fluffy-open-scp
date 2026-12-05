import { computed, onBeforeUnmount, shallowRef, watch, type Ref } from "vue";
import { command } from "@/api/tauri";
import {
  defaults,
  type FilterDocument,
  type FilterEntry,
  type FilterView,
} from "./filterColor";
export function useFilterProject(project: Ref<string>) {
  const document = shallowRef<FilterDocument | null>(null),
    bases = shallowRef<FilterView["bases"]>([]),
    preview = shallowRef<string | null>(null);
  const revision = shallowRef<string | null>(null),
    busy = shallowRef(false),
    error = shallowRef(""),
    saved = shallowRef("");
  let generation = 0;
  const dirty = computed(
    () =>
      Boolean(document.value) && JSON.stringify(document.value) !== saved.value,
  );
  const action = <T>(name: string, payload = {}) =>
    command<T>("code_flow", {
      request: { project: project.value, action: name, payload },
    });
  function failure(cause: unknown) {
    const message =
      cause && typeof cause === "object" && "message" in cause
        ? String(cause.message)
        : String(cause);
    error.value =
      message.match(/filter_[a-z_]+/)?.[0] ?? "filter_operation_failed";
  }
  function apply(view: FilterView, markSaved: boolean) {
    document.value = view.document;
    bases.value = view.bases;
    preview.value = view.preview;
    revision.value = view.documentRevision;
    if (markSaved) saved.value = JSON.stringify(view.document);
  }
  async function load() {
    const current = ++generation;
    busy.value = true;
    error.value = "";
    document.value = null;
    bases.value = [];
    preview.value = null;
    try {
      const value = await action<FilterView>("filter-project-read");
      if (current === generation) apply(value, true);
    } catch (cause) {
      if (current === generation) failure(cause);
    } finally {
      if (current === generation) busy.value = false;
    }
  }
  async function importSource(paths: {
    appPath: string;
    menuPath: string;
    enPath: string;
    zhPath: string;
  }) {
    if (busy.value) return;
    const current = generation;
    busy.value = true;
    error.value = "";
    try {
      const value = await action<FilterView>("filter-project-import", paths);
      if (current === generation) apply(value, false);
    } catch (cause) {
      if (current === generation) failure(cause);
    } finally {
      if (current === generation) busy.value = false;
    }
  }
  async function save(): Promise<boolean> {
    if (busy.value || !document.value) {
      if (!document.value) error.value = "filter_source_missing";
      return false;
    }
    if (!dirty.value) return true;
    const current = generation;
    busy.value = true;
    error.value = "";
    try {
      const value = await action<FilterView>("filter-project-save", {
        documentRevision: revision.value,
        document: document.value,
      });
      if (current !== generation) return false;
      apply(value, true);
      return true;
    } catch (cause) {
      if (current === generation) failure(cause);
      return false;
    } finally {
      if (current === generation) busy.value = false;
    }
  }
  async function importPreview(path: string) {
    if (busy.value || !document.value) return;
    const current = generation;
    busy.value = true;
    error.value = "";
    try {
      const value = await action<{ path: string; png: string }>(
        "filter-preview-import",
        { path },
      );
      if (current === generation && document.value) {
        document.value = { ...document.value, preview: value.path };
        preview.value = value.png;
      }
    } catch (cause) {
      if (current === generation) failure(cause);
    } finally {
      if (current === generation) busy.value = false;
    }
  }
  function add(): string | undefined {
    if (!document.value || document.value.entries.length >= 64) return;
    const entry: FilterEntry = {
      id: crypto.randomUUID(),
      base: 1,
      names: { zh: "新滤镜", en: "New filter" },
      parameters: { ...defaults },
    };
    document.value = {
      ...document.value,
      entries: [...document.value.entries, entry],
    };
    return entry.id;
  }
  function remove(id: string) {
    if (document.value)
      document.value = {
        ...document.value,
        entries: document.value.entries.filter((e) => e.id !== id),
      };
  }
  watch(project, load, { immediate: true });
  onBeforeUnmount(() => {
    generation++;
  });
  return {
    apply,
    document,
    bases,
    preview,
    busy,
    error,
    dirty,
    save,
    load,
    importSource,
    importPreview,
    add,
    remove,
  };
}
