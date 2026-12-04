import { onBeforeUnmount, onMounted, shallowRef, type Ref } from "vue";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { isTauri } from "@/api";

/** Tauri supplies filesystem paths; browser File.name alone is never an install path. */
export function useScmodDrop(
  target: Readonly<Ref<HTMLElement | null>>,
  accept: (paths: string[]) => Promise<void>,
) {
  const dragging = shallowRef(false);
  let disposed = false;
  let stop: (() => void) | undefined;
  function inside(position: { x: number; y: number }) {
    const rect = target.value?.getBoundingClientRect();
    if (!rect || !rect.width || !rect.height) return false;
    const scale = window.devicePixelRatio || 1;
    const x = position.x / scale,
      y = position.y / scale;
    return (
      x >= rect.left && x <= rect.right && y >= rect.top && y <= rect.bottom
    );
  }
  function domDrop(event: DragEvent) {
    dragging.value = false;
    const paths = [...(event.dataTransfer?.files ?? [])]
      .map((file) => (file as File & { path?: string }).path)
      .filter((p): p is string => typeof p === "string" && Boolean(p));
    if (paths.length) void accept(paths);
  }
  onMounted(() => {
    if (!isTauri()) return;
    void getCurrentWebview()
      .onDragDropEvent(({ payload }) => {
        if (payload.type === "leave") {
          dragging.value = false;
          return;
        }
        dragging.value = inside(payload.position);
        if (payload.type === "drop") {
          const accepted = dragging.value;
          dragging.value = false;
          if (accepted) void accept(payload.paths);
        }
      })
      .then((unlisten) => {
        if (disposed) unlisten();
        else stop = unlisten;
      })
      .catch(() => {});
  });
  onBeforeUnmount(() => {
    disposed = true;
    stop?.();
  });
  return { dragging, domDrop };
}
