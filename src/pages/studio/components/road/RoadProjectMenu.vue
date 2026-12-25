<script setup lang="ts">
import FInput from "@/components/ui/FInput.vue";
import FTextarea from "@/components/ui/FTextarea.vue";
import FButton from "@/components/ui/FButton.vue";
import Input from "@/components/ui/input/Input.vue";
import { computed, watch } from "vue";
import { useI18n } from "vue-i18n";
import { useMenuImages } from "../asset/useMenuImages";
import type { RoadMenuSettings, RoadSchema } from "./roadSchema";

const props = defineProps<{
  project: string;
  schema: RoadSchema;
  saving: boolean;
}>();
const emit = defineEmits<{
  busy: [busy: boolean];
  update: [
    patch: Partial<
      Pick<RoadSchema, "title" | "description" | "menu" | "unitCost">
    >,
  ];
}>();
const { t } = useI18n();

function updateMenu(patch: RoadMenuSettings) {
  emit("update", { menu: { ...props.schema.menu, ...patch } });
}

const { previews, importingImage, uploadMenuImage } = useMenuImages(
  () => props.project,
  () => ({
    iconPng: props.schema.menu?.iconPng ?? "",
    marqueePng: props.schema.menu?.marqueePng ?? "",
  }),
  ({ iconPng, marqueePng }) => {
    if (iconPng !== undefined) updateMenu({ iconPng });
    if (marqueePng !== undefined) updateMenu({ marqueePng });
  },
  true,
);
watch(importingImage, (value) => emit("busy", value), { flush: "sync" });
const images = computed(() =>
  (
    [
      { kind: "icon", field: "iconPng", label: "menuIcon" },
      { kind: "marquee", field: "marqueePng", label: "menuMarquee" },
    ] as const
  ).map((image) => ({ ...image, path: props.schema.menu?.[image.field] })),
);

function setPosition(event: Event) {
  const input = event.currentTarget as HTMLInputElement;
  const value = input.valueAsNumber;
  if (!input.value && !input.validity.badInput) updateMenu({ position: null });
  else if (
    Number.isInteger(value) &&
    value >= -2147483648 &&
    value <= 2147483647
  ) {
    updateMenu({ position: value });
  } else {
    input.value = String(props.schema.menu?.position ?? "");
  }
}

function setUnitCost(event: Event) {
  const input = event.currentTarget as HTMLInputElement;
  const value = input.valueAsNumber;
  if (!input.value && !input.validity.badInput) {
    emit("update", { unitCost: null });
  } else if (value >= 0 && Number.isFinite(Math.fround(value))) {
    emit("update", { unitCost: value });
  } else {
    input.value = String(props.schema.unitCost ?? "");
  }
}
</script>

<template>
  <div class="menu-grid">
    <section class="card">
      <h3>{{ t("roadAsset.project.menuEntry") }}</h3>
      <p>{{ t("roadAsset.project.nativeCategory") }}</p>
      <label
        >{{ t("flow.variant.title") }}
        <FInput
          :model-value="schema.title"
          :disabled="saving"
          @update:model-value="emit('update', { title: $event })"
        />
      </label>
      <label
        >{{ t("flow.description") }}
        <FTextarea
          :model-value="schema.description"
          :disabled="saving"
          :rows="3"
          @update:model-value="emit('update', { description: $event })"
        />
      </label>
      <label
        >{{ t("roadAsset.project.position") }}
        <Input
          type="number"
          min="-2147483648"
          max="2147483647"
          step="1"
          :model-value="schema.menu?.position ?? ''"
          :disabled="saving"
          :placeholder="t('roadAsset.project.donorDefault')"
          @change="setPosition"
        />
      </label>
      <label>
        {{ t("roadAsset.project.unitCost") }}
        <Input
          type="number"
          min="0"
          step="any"
          :model-value="schema.unitCost ?? ''"
          :disabled="saving"
          :placeholder="t('roadAsset.project.donorDefault')"
          aria-describedby="road-unit-cost-hint"
          @change="setUnitCost"
        />
      </label>
      <p id="road-unit-cost-hint">{{ t("roadAsset.project.unitCostHint") }}</p>
    </section>
    <div class="artwork">
      <section v-for="image in images" :key="image.kind" class="card">
        <h3>{{ t(`studio.assetWorkbench.${image.label}`) }}</h3>
        <img v-if="previews[image.kind]" :src="previews[image.kind]" alt="" />
        <code v-if="image.path">{{ image.path }}</code>
        <p v-else>{{ t("roadAsset.project.donorDefault") }}</p>
        <div class="actions">
          <FButton
            variant="secondary"
            type="button"
            :disabled="saving || importingImage"
            @click="uploadMenuImage(image.kind)"
          >
            {{ t("flow.variant.replaceArtwork") }}
          </FButton>
          <FButton
            variant="secondary"
            v-if="image.path"
            type="button"
            :disabled="saving || importingImage"
            @click="updateMenu({ [image.field]: '' })"
          >
            {{ t("flow.variant.clearArtwork") }}
          </FButton>
        </div>
      </section>
    </div>
  </div>
</template>

<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.menu-grid,
.card,
label {
  display: grid;
  gap: var(--space-md);
  min-inline-size: 0;
}
.card {
  background: var(--surface-elevated);
  border: 1px solid var(--border);
  border-radius: 6px;
  padding: var(--space-lg);
}
.artwork {
  display: grid;
  gap: var(--space-md);
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 205px), 1fr));
}
h3 {
  font-weight: 600;
}
p,
code {
  color: var(--muted-foreground);
  overflow-wrap: anywhere;
}
img {
  inline-size: 100%;
  block-size: 90px;
  object-fit: contain;
}
.actions {
  display: flex;
  flex-wrap: wrap;
  gap: 5px;
}
</style>
