import { computed, onBeforeUnmount, shallowRef, watch, type Ref } from "vue";
import { useI18n } from "vue-i18n";
import {
  distributionApi,
  type DistributionStatus,
  type ModPresentation,
} from "@/api/distribution";
import { useToast } from "@/composables/useToast";
import { distributionChanged } from "./useDistribution";
import { deploymentDirectoryError, modVersionError } from "./settingsValidation";
import { registerProjectWrite } from "@/lib/project-writes";
export interface DistributionDraft {
  version: string;
  enabled: boolean;
  deploymentDirectory: string;
  saveDirectory?: string;
  presentation: ModPresentation;
}
function fromStatus(value: DistributionStatus): DistributionDraft {
  return {
    version: value.version ?? "0.1.0",
    enabled: value.enabled,
    deploymentDirectory: value.deploymentDirectory.trim(),
    saveDirectory: value.saveDirectory?.trim() || undefined,
    presentation: value.presentation ?? { avatar: null, gallery: [] },
  };
}
/** Coalesces edits, preserves optimistic revisions, and flushes valid edits when Settings closes. */
export function useDistributionAutosave(
  project: Readonly<Ref<string>>,
  draft: Readonly<Ref<DistributionDraft>>,
  state: Ref<DistributionStatus | null>,
  error: Ref<string>,
  hydrating: Readonly<Ref<boolean>>,
) {
  const { t } = useI18n(),
    toast = useToast();
  const saving = shallowRef(false),
    saved = shallowRef(false),
    dirty = shallowRef(false);
  const validation = computed(
    () =>
      modVersionError(draft.value.version) ||
      deploymentDirectoryError(draft.value.deploymentDirectory) ||
      deploymentDirectoryError(draft.value.saveDirectory ?? "") ||
      (state.value?.requiresSaveDirectory && !draft.value.saveDirectory?.trim()
        ? "distribution.saveDirectoryRequired"
        : ""),
  );
  const pending = new Map<
    string,
    { draft: DistributionDraft; base: DistributionStatus }
  >();
  const committed = new Map<string, DistributionStatus>();
  const unregister = new Map<string, () => void>();
  const failures = new Map<string, string>();
  let running: Promise<void> | undefined;
  function register(target: string) {
    if (!unregister.has(target))
      unregister.set(
        target,
        registerProjectWrite(target, async () => {
          clearTimeout(timer);
          await drain();
          if (failures.has(target)) throw new Error(failures.get(target));
        }),
      );
  }
  let timer: ReturnType<typeof setTimeout> | undefined,
    disposed = false,
    inFlight = "",
    lastWarning = "";
  const snapshot = () => ({
    ...draft.value,
    version: draft.value.version.trim(),
    deploymentDirectory: draft.value.deploymentDirectory.trim(),
    saveDirectory: draft.value.saveDirectory?.trim() || undefined,
  });
  const same = (a: unknown, b: unknown) =>
    JSON.stringify(a) === JSON.stringify(b);
  function failed(cause: unknown, target: string) {
    const detail =
      cause && typeof cause === "object" && "message" in cause
        ? String(cause.message)
        : String(cause);
    const message = detail.includes("project_changed")
      ? t("distribution.projectChanged")
      : t("distribution.autosaveFailed", { detail });
    failures.set(target, message);
    if (disposed) {
      unregister.get(target)?.();
      unregister.delete(target);
    }
    if (!disposed && target === project.value) {
      error.value = message;
      saved.value = false;
      dirty.value = true;
    }
    toast.error(message, { duration: 8000 });
  }
  function drain(): Promise<void> {
    if (running) return running;
    running = run().finally(() => {
      running = undefined;
    });
    return running;
  }
  async function run() {
    saving.value = true;
    let hadError = false;
    try {
      while (pending.size) {
        const [target, entry] = pending.entries().next().value!;
        pending.delete(target);
        const base = committed.get(target) ?? entry.base;
        inFlight = target;
        try {
          const result = await distributionApi.save({
            project: target,
            revision: base.revision,
            ...entry.draft,
          });
          committed.set(target, result);
          const current = !disposed && target === project.value;
          const finished =
            !pending.has(target) && (!current || same(snapshot(), entry.draft));
          if (current) {
            state.value = result;
            saved.value = finished;
            dirty.value = !finished;
            error.value = "";
          }
          if (finished) {
            failures.delete(target);
            unregister.get(target)?.();
            unregister.delete(target);
            toast.success(t("distribution.autosaveSaved"));
          }
        } catch (cause) {
          hadError = true;
          pending.delete(target);
          failed(cause, target);
        }
      }
    } finally {
      inFlight = "";
      saving.value = false;
      if (!hadError) window.dispatchEvent(new Event(distributionChanged));
    }
  }
  function enqueue() {
    if (hydrating.value) return;
    const base = state.value;
    if (!base) return;
    const value = snapshot();
    if (
      same(value, fromStatus(base)) &&
      inFlight !== project.value &&
      !pending.has(project.value)
    ) {
      dirty.value = false;
      saved.value = false;
      error.value = "";
      failures.delete(project.value);
      unregister.get(project.value)?.();
      unregister.delete(project.value);
      return;
    }
    const wasDirty = dirty.value;
    dirty.value = true;
    register(project.value);
    saved.value = false;
    if (validation.value) {
      failures.set(project.value, t(validation.value));
      pending.delete(project.value);
      if (lastWarning !== validation.value) {
        toast.warning(t(validation.value));
        lastWarning = validation.value;
      }
      return;
    }
    lastWarning = "";
    failures.delete(project.value);
    error.value = "";
    if (!wasDirty) toast.info(t("distribution.autosavePending"));
    if (!saving.value) committed.set(project.value, base);
    pending.set(project.value, {
      draft: JSON.parse(JSON.stringify(value)) as DistributionDraft,
      base,
    });
    clearTimeout(timer);
    timer = setTimeout(() => {
      void drain();
    }, 300);
  }
  watch(draft, enqueue, { flush: "sync" });
  watch(project, () => {
    dirty.value = false;
    saved.value = false;
    lastWarning = "";
  });
  async function retry() {
    if (validation.value || saving.value) return;
    const target = project.value;
    try {
      const latest = await distributionApi.status(target);
      if (target !== project.value) return;
      state.value = latest;
      committed.set(target, latest);
      enqueue();
      clearTimeout(timer);
      await drain();
    } catch (cause) {
      failed(cause, target);
    }
  }
  function beforeUnload(event: BeforeUnloadEvent) {
    if (dirty.value) {
      event.preventDefault();
      event.returnValue = "";
    }
  }
  window.addEventListener("beforeunload", beforeUnload);
  onBeforeUnmount(() => {
    disposed = true;
    clearTimeout(timer);
    window.removeEventListener("beforeunload", beforeUnload);
    if (pending.size) void drain();
    else if (dirty.value && !saving.value) {
      toast.warning(t("distribution.unsavedChanges"), { duration: 8000 });
      unregister.get(project.value)?.();
      unregister.delete(project.value);
    }
  });
  return { saving, saved, dirty, validation, retry };
}
