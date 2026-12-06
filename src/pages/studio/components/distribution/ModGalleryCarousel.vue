<script setup lang="ts">
import { computed, shallowRef, watch } from "vue";
import { useI18n } from "vue-i18n";
import type { GalleryImage } from "@/api/distribution";
const props = defineProps<{
  images: GalleryImage[];
  previews: Record<string, string>;
}>();
const emit = defineEmits<{ update: [images: GalleryImage[]] }>();
const { t } = useI18n();
const selected = shallowRef("");
const thumbnails = shallowRef<HTMLElement | null>(null);
const index = computed(() =>
  Math.max(
    0,
    props.images.findIndex((image) => image.path === selected.value),
  ),
);
const active = computed(() => props.images[index.value]);
watch(
  () => props.images.map((image) => image.path),
  (paths, previous) => {
    if (!paths.includes(selected.value)) {
      const oldIndex = previous?.indexOf(selected.value) ?? 0;
      selected.value =
        paths[Math.max(0, Math.min(oldIndex, paths.length - 1))] ?? "";
    }
  },
  { immediate: true },
);
watch(
  index,
  () => {
    thumbnails.value
      ?.querySelector('[aria-current="true"]')
      ?.scrollIntoView?.({ block: "nearest", inline: "nearest" });
  },
  { flush: "post" },
);
function step(delta: number) {
  if (props.images.length < 2) return;
  const next =
    (index.value + delta + props.images.length) % props.images.length;
  selected.value = props.images[next]!.path;
}
function keyboard(event: KeyboardEvent) {
  if (event.target !== event.currentTarget) return;
  if (event.key === "ArrowLeft" || event.key === "ArrowRight") {
    event.preventDefault();
    step(event.key === "ArrowLeft" ? -1 : 1);
  }
}
function remove() {
  emit(
    "update",
    props.images.filter((_, i) => i !== index.value),
  );
}
function move(delta: number) {
  const images = [...props.images],
    from = index.value,
    to = from + delta;
  if (to < 0 || to >= images.length) return;
  [images[from], images[to]] = [images[to]!, images[from]!];
  emit("update", images);
}
function caption(language: string, value: string) {
  emit(
    "update",
    props.images.map((image, i) => {
      if (i !== index.value) return image;
      const caption = { ...image.caption };
      if (value.trim()) caption[language] = value;
      else delete caption[language];
      return { ...image, caption };
    }),
  );
}
</script>
<template>
  <section
    v-if="active"
    class="gallery"
    :aria-label="t('distribution.gallery', { count: images.length })"
  >
    <div class="gallery-main">
      <div class="gallery-navigation">
        <button
          type="button"
          :disabled="images.length < 2"
          :aria-label="t('distribution.previousImage')"
          @click="step(-1)"
        >
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <path d="m14 6-6 6 6 6" />
          </svg>
        </button>
        <div
          class="gallery-stage"
          tabindex="0"
          :aria-label="t('distribution.galleryImage', { index: index + 1 })"
          @keydown="keyboard"
        >
          <img
            v-if="previews[active.path]"
            :src="previews[active.path]"
            :alt="t('distribution.galleryImage', { index: index + 1 })"
          />
        </div>
        <button
          type="button"
          :disabled="images.length < 2"
          :aria-label="t('distribution.nextImage')"
          @click="step(1)"
        >
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <path d="m10 6 6 6-6 6" />
          </svg>
        </button>
      </div>
      <p class="gallery-position" role="status" aria-live="polite">
        {{
          t("distribution.galleryPosition", {
            index: index + 1,
            count: images.length,
          })
        }}
      </p>
    </div>
    <div class="gallery-side">
      <div v-if="images.length > 1" ref="thumbnails" class="gallery-thumbnails">
        <button
          v-for="(image, i) in images"
          :key="image.path"
          type="button"
          :aria-label="t('distribution.showImage', { index: i + 1 })"
          :aria-current="i === index ? 'true' : undefined"
          @click="selected = image.path"
        >
          <img v-if="previews[image.path]" :src="previews[image.path]" alt="" />
          <span v-else>{{ i + 1 }}</span>
        </button>
      </div>
      <label
        v-for="language in ['zh-CN', 'en-US']"
        :key="`${active.path}-${language}`"
      >
        <span class="ui-label">{{
          t("distribution.caption", { language, index: index + 1 })
        }}</span>
        <input
          class="ui-input"
          type="text"
          :value="active.caption?.[language] ?? ''"
          @input="caption(language, ($event.target as HTMLInputElement).value)"
        />
      </label>
      <div class="gallery-actions">
        <button
          type="button"
          class="ui-btn sm"
          :disabled="index === 0"
          :aria-label="t('distribution.moveImageUp', { index: index + 1 })"
          @click="move(-1)"
        >
          {{ t("distribution.moveUp") }}
        </button>
        <button
          type="button"
          class="ui-btn sm"
          :disabled="index === images.length - 1"
          :aria-label="t('distribution.moveImageDown', { index: index + 1 })"
          @click="move(1)"
        >
          {{ t("distribution.moveDown") }}
        </button>
        <button
          type="button"
          class="ui-btn sm ghost"
          :aria-label="t('distribution.removeImage', { index: index + 1 })"
          @click="remove"
        >
          {{ t("distribution.remove") }}
        </button>
      </div>
    </div>
  </section>
</template>
<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
/* Stacked by default; the owning gallery block is the query container. */
.gallery {
  display: grid;
  gap: var(--space-lg);
  grid-template-columns: minmax(0, 1fr);
  min-width: 0;
}
@container (min-width: 820px) {
  .gallery {
    gap: var(--space-md) var(--space-xl);
    grid-template-columns: minmax(0, 1.7fr) minmax(280px, 1fr);
  }
}
.gallery-main {
  align-content: start;
  display: grid;
  gap: var(--space-md);
  min-width: 0;
}
.gallery-navigation {
  align-items: center;
  display: grid;
  gap: var(--space-sm);
  grid-template-columns: 30px minmax(0, 1fr) 30px;
}
.gallery-stage {
  aspect-ratio: 16 / 9;
  /* Fill the column; the ratio then follows the width up to the height cap. */
  width: 100%;
  background: var(--background);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  display: grid;
  max-height: 430px;
  min-width: 0;
  overflow: hidden;
  place-items: center;
}
.gallery-stage:focus-visible,
.gallery-side :focus-visible {
  outline: 2px solid var(--ring);
  outline-offset: 2px;
}
.gallery-stage img {
  height: 100%;
  object-fit: contain;
  width: 100%;
}
.gallery-navigation button {
  background: var(--surface-elevated);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  color: var(--muted-foreground);
  cursor: pointer;
  display: grid;
  height: var(--control-height);
  padding: 0;
  place-items: center;
  width: 30px;
}
.gallery-navigation button:hover:not(:disabled) {
  background: var(--surface-hover);
  border-color: var(--border-strong);
  color: var(--foreground);
}
.gallery-navigation button:disabled {
  cursor: not-allowed;
  opacity: 0.5;
}
.gallery-navigation svg {
  fill: none;
  height: 16px;
  stroke: currentColor;
  stroke-width: 1.7;
  width: 16px;
}
.gallery-position {
  color: var(--muted-foreground);
  font-size: var(--text-caption);
  font-variant-numeric: tabular-nums;
  margin: 0;
  text-align: center;
}
.gallery-side {
  align-content: start;
  background: color-mix(in srgb, var(--background) 22%, transparent);
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  display: grid;
  gap: var(--space-md);
  min-width: 0;
  padding: var(--space-lg);
}
.gallery-thumbnails {
  display: flex;
  gap: var(--space-sm);
  overflow-x: auto;
  padding: 3px;
}
.gallery-thumbnails button {
  background: var(--background);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  color: var(--muted-foreground);
  cursor: pointer;
  flex: 0 0 56px;
  font-size: var(--text-caption);
  height: var(--control-height);
  padding: var(--space-2xs);
}
.gallery-thumbnails button[aria-current="true"] {
  border-color: var(--primary);
  box-shadow: 0 0 0 1px var(--primary);
}
.gallery-thumbnails img {
  border-radius: 2px;
  display: block;
  height: 100%;
  object-fit: cover;
  width: 100%;
}
.gallery-side label {
  display: grid;
  font-size: var(--text-caption);
  gap: 5px;
}
.gallery-actions {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-md);
}
</style>
