<script setup lang="ts">
/**
 * Shared mod artwork editor: avatar plus ordered, captioned gallery.
 * Purely presentational — the owner supplies previews and performs uploads.
 */
import { useI18n } from "vue-i18n";
import FIcon from "@/components/extensions/FIcon.vue";
import type { ModPresentation } from "@/api/distribution";
import ModGalleryCarousel from "./ModGalleryCarousel.vue";
defineProps<{
  previews: Record<string, string>;
  disabled?: boolean;
  /** Remounts the gallery whenever the owning project changes. */
  project?: string;
}>();
const model = defineModel<ModPresentation>({ required: true });
const emit = defineEmits<{ upload: [kind: "avatar" | "gallery"] }>();
const { t } = useI18n();
</script>
<template>
  <div class="artwork-layout">
    <div class="avatar-block">
      <span class="ui-label">{{ t("distribution.avatar") }}</span>
      <span class="ui-avatar">
        <img
          v-if="model.avatar && previews[model.avatar]"
          :src="previews[model.avatar]"
          :alt="t('distribution.avatar')"
          class="avatar"
        />
        <FIcon v-else name="Image" :size="22" aria-label="" />
      </span>
      <div class="ui-actions">
        <button
          type="button"
          class="ui-btn"
          :disabled="disabled"
          @click="emit('upload', 'avatar')"
        >
          {{ t("distribution.uploadAvatar") }}
        </button>
        <button
          v-if="model.avatar"
          type="button"
          class="ui-btn ghost"
          :disabled="disabled"
          @click="model = { ...model, avatar: null }"
        >
          {{ t("distribution.removeAvatar") }}
        </button>
      </div>
    </div>
    <div class="gallery-block">
      <div class="gallery-heading">
        <span class="ui-label">{{
          t("distribution.gallery", { count: model.gallery.length })
        }}</span>
        <button
          type="button"
          class="ui-btn"
          :disabled="disabled || model.gallery.length >= 32"
          @click="emit('upload', 'gallery')"
        >
          <FIcon name="Plus" :size="14" aria-label="" />
          {{ t("distribution.addGallery") }}
        </button>
      </div>
      <ModGalleryCarousel
        :key="project"
        :images="model.gallery"
        :previews="previews"
        @update="model = { ...model, gallery: $event }"
      />
      <p v-if="!model.gallery.length" class="gallery-empty">
        <FIcon name="Image" :size="20" aria-label="" />
        {{ t("distribution.galleryEmpty") }}
      </p>
    </div>
  </div>
</template>
<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.artwork-layout {
  align-items: start;
  display: grid;
  gap: var(--space-xl) var(--space-2xl);
  grid-template-columns: minmax(0, 1fr);
}
/* The enclosing card is the query container: the avatar moves beside the gallery when wide. */
@container (min-width: 760px) {
  .artwork-layout {
    grid-template-columns: 200px minmax(0, 1fr);
  }
}
.avatar-block {
  align-content: start;
  display: grid;
  gap: var(--space-md);
  justify-items: start;
}
/* The gallery block is its own container so its two-column view keys off its width. */
.gallery-block {
  container-type: inline-size;
  display: grid;
  gap: var(--space-md);
  min-width: 0;
}
.gallery-heading {
  align-items: center;
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-md) var(--space-lg);
  justify-content: space-between;
}
.gallery-empty {
  align-items: center;
  border: 1px dashed var(--border);
  border-radius: var(--radius-md);
  color: var(--muted-foreground);
  display: flex;
  font-size: var(--text-caption);
  gap: var(--space-md);
  justify-content: center;
  margin: 0;
  min-height: 72px;
}
</style>
