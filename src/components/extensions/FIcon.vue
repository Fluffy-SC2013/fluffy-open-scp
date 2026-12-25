<script setup lang="ts">
import { computed } from "vue";
import { CircleHelp, LoaderCircle, Loader2 } from "lucide-vue-next";
import { resolveIcon } from "@/lib/icons";

interface Props {
  name: string;
  color?: string;
  size?: number | string;
  strokeWidth?: number;
  ariaLabel?: string;
  spin?: boolean;
}

const props = withDefaults(defineProps<Props>(), {
  size: 18,
  strokeWidth: 1.8,
  spin: undefined,
});
const icon = computed(() => resolveIcon(props.name) ?? CircleHelp);
const spinning = computed(
  () => props.spin ?? (icon.value === LoaderCircle || icon.value === Loader2),
);
const style = computed(() => ({
  color: props.color,
  height: typeof props.size === "number" ? `${props.size}px` : props.size,
  width: typeof props.size === "number" ? `${props.size}px` : props.size,
}));
</script>

<template>
  <component
    :is="icon"
    :class="{ 'f-icon-spin': spinning }"
    :style="style"
    :stroke-width="props.strokeWidth"
    :aria-hidden="props.ariaLabel ? undefined : 'true'"
    :aria-label="props.ariaLabel"
    :role="props.ariaLabel ? 'img' : undefined"
  />
</template>
<style scoped>
.f-icon-spin {
  animation: f-icon-rotate 0.9s linear infinite;
  transform-origin: center;
  transform-box: fill-box;
}
@keyframes f-icon-rotate {
  to {
    transform: rotate(1turn);
  }
}
/* Loading is essential state feedback; reduced motion uses a slower rotation. */
@media (prefers-reduced-motion: reduce) {
  .f-icon-spin {
    animation-duration: 2s !important;
    animation-iteration-count: infinite !important;
  }
}
</style>
