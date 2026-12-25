<script setup lang="ts">
import { ref } from "vue";
import { useI18n } from "vue-i18n";
import { ChevronDown, FlipHorizontal2, PanelsTopLeft } from "lucide-vue-next";
import FDropdown from "@/components/ui/FDropdown.vue";
import {
  mirrorHalf,
  stripWidths,
  type RoadStrip,
  type StripKind,
} from "./roadDraft";
import { recipeDraft } from "./roadSchema";

const props = defineProps<{ strips: readonly RoadStrip[] }>();
const emit = defineEmits<{ update: [RoadStrip[]] }>();
const { t } = useI18n();
const presets = ref(false);
const mirrors = ref(false);
const choices = ["lowStreet", "mediumStreet", "oneWay"] as const;
function applyPreset(choice: (typeof choices)[number]) {
  presets.value = false;
  const kinds: StripKind[] = [
    "walk",
    "forward",
    "forward",
    "forward",
    "forward",
    "walk",
  ];
  emit(
    "update",
    choice === "oneWay"
      ? kinds.map((kind) => ({
          id: crypto.randomUUID(),
          kind,
          width: stripWidths[kind],
        }))
      : recipeDraft(choice),
  );
}
function mirror(from: "left" | "right") {
  mirrors.value = false;
  emit("update", mirrorHalf(props.strips, from));
}
</script>
<template>
  <div class="menus">
    <FDropdown v-model:open="presets"
      ><template #trigger
        ><button
          class="trigger"
          type="button"
          aria-haspopup="menu"
          :aria-expanded="presets"
        >
          <PanelsTopLeft />{{ t("roadAsset.sectionTools.presets")
          }}<ChevronDown /></button
      ></template>
      <button
        v-for="choice in choices"
        :key="choice"
        type="button"
        role="menuitem"
        @click="applyPreset(choice)"
      >
        {{ t("roadAsset.sectionTools." + choice) }}
      </button></FDropdown
    >
    <FDropdown v-if="strips.length > 1" v-model:open="mirrors"
      ><template #trigger
        ><button
          class="trigger"
          type="button"
          aria-haspopup="menu"
          :aria-expanded="mirrors"
        >
          <FlipHorizontal2 />{{ t("roadAsset.sectionTools.mirror")
          }}<ChevronDown /></button
      ></template>
      <button
        v-for="from in ['left', 'right'] as const"
        :key="from"
        type="button"
        role="menuitem"
        @click="mirror(from)"
      >
        {{ t("roadAsset.sectionTools." + from) }}
      </button></FDropdown
    >
  </div>
</template>
<style scoped>
.menus,
.trigger {
  display: flex;
  align-items: center;
  gap: var(--space-sm);
}
.trigger {
  background: var(--surface);
  color: var(--foreground);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  padding: var(--space-xs) var(--space-md);
  font: inherit;
  cursor: pointer;
}
.trigger:hover {
  background: var(--surface-hover);
}
.trigger svg {
  width: 14px;
  height: 14px;
}
</style>
