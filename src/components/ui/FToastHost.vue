<script setup lang="ts">
import { computed, onBeforeUnmount, watch } from "vue";
import { AnimatePresence, motion, useReducedMotion } from "motion-v";
import { useToast } from "@/composables/useToast";
import { motionExit, motionSpring } from "@/lib/motion/presets";

const { toasts, dismiss } = useToast();

/**
 * 右下角通知动画（motion-v）：从右侧滑入 + 轻微缩放，关闭时右滑淡出；
 * 剩余条目用 layout 动画补位。`prefers-reduced-motion` 下只做淡入淡出。
 */
const reduced = useReducedMotion();
const toastMotion = computed(() =>
  reduced.value
    ? {
        initial: { opacity: 0 },
        animate: { opacity: 1 },
        exit: { opacity: 0 },
        transition: { duration: 0.12 },
      }
    : {
        initial: { opacity: 0, x: 40, scale: 0.96 },
        animate: { opacity: 1, x: 0, scale: 1 },
        exit: {
          opacity: 0,
          x: 40,
          scale: 0.96,
          transition: motionExit,
        },
        transition: motionSpring,
      },
);
const timers = new Map<number, ReturnType<typeof setTimeout>>();
watch(
  toasts,
  (items) => {
    for (const item of items) {
      if (timers.has(item.id)) continue;
      timers.set(
        item.id,
        setTimeout(() => {
          dismiss(item.id);
          timers.delete(item.id);
        }, item.duration),
      );
    }
    for (const [id, timer] of timers)
      if (!items.some((item) => item.id === id)) {
        clearTimeout(timer);
        timers.delete(id);
      }
  },
  { deep: true },
);
onBeforeUnmount(() => {
  for (const timer of timers.values()) clearTimeout(timer);
});
</script>

<template>
  <Teleport to="body">
    <ol class="f-toast-host" aria-live="polite">
      <AnimatePresence>
        <motion.li
          v-for="toast in toasts"
          :key="toast.id"
          v-bind="toastMotion"
          :layout="!reduced"
          class="f-toast"
          :class="`f-toast-${toast.tone}`"
        >
          <div>
            <strong v-if="toast.title">{{ toast.title }}</strong>
            <p>{{ toast.message }}</p>
          </div>
          <button
            type="button"
            :aria-label="$t('toast.dismiss')"
            @click="dismiss(toast.id)"
          >
            ×
          </button>
        </motion.li>
      </AnimatePresence>
    </ol>
  </Teleport>
</template>

<style scoped>
.f-toast-host {
  display: grid;
  gap: var(--space-md);
  inset: auto 18px 18px auto;
  list-style: none;
  margin: 0;
  padding: 0;
  position: fixed;
  width: min(380px, calc(100vw - 36px));
  z-index: 120;
}
.f-toast {
  align-items: flex-start;
  background: var(--surface-elevated);
  border: 1px solid var(--border);
  border-inline-start: 3px solid var(--primary);
  border-radius: var(--radius-md);
  box-shadow: var(--shadow-md);
  display: flex;
  gap: var(--space-lg);
  justify-content: space-between;
  padding: var(--space-lg) 13px;
}
.f-toast-success {
  border-inline-start-color: var(--success);
}
.f-toast-warning {
  border-inline-start-color: var(--warning);
}
.f-toast-error {
  border-inline-start-color: var(--danger);
}
.f-toast strong {
  font-size: var(--text-body);
}
.f-toast p {
  color: var(--muted-foreground);
  font-size: var(--text-caption);
  line-height: 1.45;
  margin: 3px 0 0;
}
.f-toast button {
  background: transparent;
  border: 0;
  color: var(--muted-foreground);
  cursor: pointer;
  font-size: var(--text-title);
  line-height: 1;
  padding: 0;
}
</style>

<style scoped>
.f-toast {
  --toast-tone: var(--info);
  background: var(--card-material);
  backdrop-filter: var(--card-filter);
  border: 1px solid color-mix(in srgb, var(--toast-tone) 42%, var(--border));
  border-radius: var(--radius-lg);
  box-shadow:
    var(--shadow-lg),
    inset 0 1px 0 color-mix(in srgb, var(--foreground) 8%, transparent);
}
.f-toast-success {
  --toast-tone: var(--success);
}
.f-toast-warning {
  --toast-tone: var(--warning);
}
.f-toast-error {
  --toast-tone: var(--danger);
}
.f-toast strong {
  color: var(--toast-tone);
}
</style>
