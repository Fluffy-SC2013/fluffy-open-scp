import { onBeforeUnmount, onMounted, shallowRef, watch, type Ref } from "vue";
import { distributionApi, type DistributionStatus } from "@/api/distribution";
import { subscribe, type BuildQueueEventPayload } from "@/api/tauri";
export const distributionChanged = "openscp:distribution-changed";
export function useDistribution(project: Readonly<Ref<string>>) {
  const state = shallowRef<DistributionStatus | null>(null);
  const error = shallowRef("");
  let sequence = 0;
  let disposed = false;
  let unlisten: (() => void) | undefined;
  async function refresh() {
    const ticket = ++sequence;
    const current = project.value;
    if (!current) {
      state.value = null;
      return;
    }
    try {
      const next = await distributionApi.status(current);
      if (!disposed && ticket === sequence) {
        state.value = next;
        error.value = "";
      }
    } catch (cause) {
      if (!disposed && ticket === sequence) {
        state.value = null;
        error.value =
          cause && typeof cause === "object" && "message" in cause
            ? String(cause.message)
            : String(cause);
      }
    }
  }
  watch(
    project,
    () => {
      state.value = null;
      void refresh();
    },
    { immediate: true },
  );
  const changed = () => {
    void refresh();
  };
  onMounted(() => {
    window.addEventListener(distributionChanged, changed);
    void subscribe<BuildQueueEventPayload>("build-queue:event", (event) => {
      if (event.status === "finished" || event.status === "failed")
        void refresh();
    })
      .then((stop) => {
        if (disposed) stop();
        else unlisten = stop;
      })
      .catch(() => {});
  });
  onBeforeUnmount(() => {
    disposed = true;
    ++sequence;
    unlisten?.();
    window.removeEventListener(distributionChanged, changed);
  });
  return { state, error, refresh };
}
