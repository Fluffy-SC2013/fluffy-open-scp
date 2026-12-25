<script setup lang="ts" generic="Tab extends string">
import { useI18n } from "vue-i18n";
import FIcon from "@/components/extensions/FIcon.vue";

const props = defineProps<{
  tabs: readonly { id: Tab; icon: string; labelKey: string }[];
  label: string;
}>();
const selected = defineModel<Tab>({ required: true });
const { t } = useI18n();
function moveTab(event: KeyboardEvent) {
  if (
    !["ArrowUp", "ArrowDown", "Home", "End"].includes(event.key) ||
    !props.tabs.length
  )
    return;
  event.preventDefault();
  const current = props.tabs.findIndex((tab) => tab.id === selected.value);
  const next =
    event.key === "Home"
      ? 0
      : event.key === "End"
        ? props.tabs.length - 1
        : (current + (event.key === "ArrowDown" ? 1 : -1) + props.tabs.length) %
          props.tabs.length;
  selected.value = props.tabs[next]!.id;
  (event.currentTarget as HTMLElement)
    .querySelectorAll<HTMLButtonElement>("button")
    [next]?.focus();
}
</script>

<template>
  <nav
    class="project-tabs"
    role="tablist"
    aria-orientation="vertical"
    :aria-label="label"
    @keydown="moveTab"
  >
    <button
      v-for="tab in tabs"
      :key="tab.id"
      type="button"
      role="tab"
      :aria-selected="selected === tab.id"
      :tabindex="selected === tab.id ? 0 : -1"
      :class="{ active: selected === tab.id }"
      @click="selected = tab.id"
    >
      <FIcon :name="tab.icon" :size="13" aria-label="" />
      {{ t(tab.labelKey) }}
    </button>
  </nav>
</template>

<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.project-tabs {
  border-inline-end: 1px solid var(--border);
  display: flex;
  flex-direction: column;
  gap: var(--space-2xs);
  min-inline-size: 168px;
  padding: var(--space-md) var(--space-md);
  overflow-y: auto;
}
.project-tabs button {
  align-items: center;
  background: transparent;
  border: 0;
  border-radius: var(--radius-sm);
  color: var(--muted-foreground);
  cursor: pointer;
  display: flex;
  font: inherit;
  font-size: var(--text-caption);
  gap: 7px;
  min-height: var(--control-height);
  padding: 0 9px;
  text-align: start;
}
.project-tabs button:hover {
  background: var(--surface-hover);
  color: var(--foreground);
}
.project-tabs button.active {
  background: color-mix(in srgb, var(--primary) 14%, transparent);
  color: var(--primary);
  font-weight: 600;
}
</style>
