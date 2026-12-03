<script setup lang="ts">
import { computed, onBeforeUnmount, shallowRef, watch } from "vue";
import { useI18n } from "vue-i18n";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import type { GalleryImage, ModPresentation } from "@/api/distribution";
const props = defineProps<{ project: string; disabled: boolean }>();
const model = defineModel<ModPresentation>({ required: true });
const emit = defineEmits<{ busy: [value: boolean] }>();
const { t } = useI18n();
const previews = shallowRef<Record<string, string>>({});
const busy = shallowRef(false);
const error = shallowRef(false);
const imagePaths = computed(() => [
  ...new Set(
    [model.value.avatar, ...model.value.gallery.map((g) => g.path)].filter(
      (p): p is string => !!p,
    ),
  ),
]);
let sequence = 0;
const flow = <T,>(project: string, action: string, payload: object) =>
  invoke<T>("code_flow", { request: { project, action, payload } });
watch(
  [() => props.project, () => imagePaths.value.join("|")],
  async ([project], _, cleanup) => {
    let current = true;
    cleanup(() => {
      current = false;
    });
    previews.value = {};
    const paths = imagePaths.value;
    try {
      const images = await Promise.all(
        paths.map(async (asset) => {
          const image = await flow<{ data: string }>(
            project,
            "read-mod-image",
            { asset },
          );
          return [asset, image.data] as const;
        }),
      );
      if (current) previews.value = Object.fromEntries(images);
    } catch {
      if (current) error.value = true;
    }
  },
  { immediate: true },
);
watch(
  () => props.project,
  () => {
    ++sequence;
    error.value = false;
  },
);
onBeforeUnmount(() => {
  ++sequence;
});
async function upload(kind: "avatar" | "gallery") {
  if (busy.value || props.disabled) return;
  const ticket = ++sequence,
    project = props.project;
  busy.value = true;
  emit("busy", true);
  error.value = false;
  try {
    const selection = await open({
      multiple: kind === "gallery",
      filters: [
        {
          name: t("distribution.imageFiles"),
          extensions: ["png", "jpg", "jpeg", "webp"],
        },
      ],
    });
    if (!selection || ticket !== sequence) return;
    const paths = Array.isArray(selection) ? selection : [selection];
    if (kind === "gallery" && paths.length + model.value.gallery.length > 32)
      throw new Error("limit");
    const imported = [];
    for (const path of paths)
      imported.push(
        await flow<{ asset: string }>(project, "import-mod-image", { path }),
      );
    if (ticket !== sequence) return;
    if (kind === "avatar")
      model.value = { ...model.value, avatar: imported[0]!.asset };
    else {
      const unique = new Set(model.value.gallery.map((g) => g.path));
      const additions = imported.filter(
        (image) => !unique.has(image.asset) && !!unique.add(image.asset),
      );
      model.value = {
        ...model.value,
        gallery: [
          ...model.value.gallery,
          ...additions.map((image) => ({ path: image.asset })),
        ],
      };
    }
  } catch {
    if (ticket === sequence) error.value = true;
  } finally {
    busy.value = false;
    emit("busy", false);
  }
}
function remove(index: number) {
  model.value = {
    ...model.value,
    gallery: model.value.gallery.filter((_, i) => i !== index),
  };
}
function move(index: number, delta: number) {
  const gallery = [...model.value.gallery];
  [gallery[index], gallery[index + delta]] = [
    gallery[index + delta]!,
    gallery[index]!,
  ];
  model.value = { ...model.value, gallery };
}
function caption(index: number, locale: string, value: string) {
  const gallery: GalleryImage[] = model.value.gallery.map((image, i) => {
    if (i !== index) return image;
    const caption = { ...image.caption };
    if (value.trim()) caption[locale] = value;
    else delete caption[locale];
    return { ...image, caption };
  });
  model.value = { ...model.value, gallery };
}
</script>
<template>
  <fieldset class="mod-artwork" :disabled="disabled || busy">
    <legend>{{ t("distribution.artworkTitle") }}</legend>
    <p class="hint">{{ t("distribution.artworkHint") }}</p>
    <div class="avatar-row">
      <img
        v-if="model.avatar && previews[model.avatar]"
        :src="previews[model.avatar]"
        :alt="t('distribution.avatar')"
        class="avatar"
      />
      <div class="buttons">
        <button type="button" @click="upload('avatar')">
          {{ t("distribution.uploadAvatar") }}
        </button>
        <button
          v-if="model.avatar"
          type="button"
          @click="model = { ...model, avatar: null }"
        >
          {{ t("distribution.removeAvatar") }}
        </button>
      </div>
    </div>
    <div class="gallery-heading">
      <span>{{
        t("distribution.gallery", { count: model.gallery.length })
      }}</span>
      <button
        type="button"
        :disabled="model.gallery.length >= 32"
        @click="upload('gallery')"
      >
        {{ t("distribution.addGallery") }}
      </button>
    </div>
    <ol class="gallery">
      <li v-for="(image, index) in model.gallery" :key="image.path">
        <img
          v-if="previews[image.path]"
          :src="previews[image.path]"
          :alt="t('distribution.galleryImage', { index: index + 1 })"
        />
        <label v-for="language in ['zh-CN', 'en-US']" :key="language">
          <span>{{
            t("distribution.caption", { language, index: index + 1 })
          }}</span>
          <input
            type="text"
            :value="image.caption?.[language] ?? ''"
            @input="
              caption(
                index,
                language,
                ($event.target as HTMLInputElement).value,
              )
            "
          />
        </label>
        <div class="buttons">
          <button
            type="button"
            :disabled="index === 0"
            :aria-label="t('distribution.moveImageUp', { index: index + 1 })"
            @click="move(index, -1)"
          >
            {{ t("distribution.moveUp") }}
          </button>
          <button
            type="button"
            :disabled="index === model.gallery.length - 1"
            :aria-label="t('distribution.moveImageDown', { index: index + 1 })"
            @click="move(index, 1)"
          >
            {{ t("distribution.moveDown") }}
          </button>
          <button
            type="button"
            :aria-label="t('distribution.removeImage', { index: index + 1 })"
            @click="remove(index)"
          >
            {{ t("distribution.remove") }}
          </button>
        </div>
      </li>
    </ol>
  </fieldset>
  <p v-if="busy" role="status">{{ t("distribution.uploading") }}</p>
  <p v-if="error" role="alert">{{ t("distribution.artworkFailed") }}</p>
</template>
<style scoped>
.mod-artwork {
  border: 0;
  border-top: 1px solid var(--border);
  padding: 16px 0 0;
  min-width: 0;
  display: grid;
  gap: 12px;
}
.mod-artwork legend {
  font-size: 13px;
  padding-right: 8px;
}
.hint {
  color: var(--muted-foreground);
  font-size: 12px;
  margin: 0;
}
.avatar-row,
.buttons,
.gallery-heading {
  display: flex;
  gap: 8px;
  align-items: center;
  flex-wrap: wrap;
}
.gallery-heading {
  justify-content: space-between;
  font-size: 13px;
}
.avatar {
  width: 72px;
  height: 72px;
  object-fit: contain;
  border-radius: var(--radius-md);
}
.gallery {
  display: grid;
  gap: 14px;
  margin: 0;
  padding: 0;
  list-style: none;
}
.gallery li {
  display: grid;
  gap: 8px;
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  padding: 10px;
}
.gallery img {
  width: 100%;
  max-height: 200px;
  object-fit: contain;
}
.gallery label {
  display: grid;
  gap: 4px;
  font-size: 12px;
}
.gallery input,
button {
  padding: 7px 10px;
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  background: var(--background);
  color: var(--foreground);
}
.gallery input {
  width: 100%;
  min-width: 0;
}
button {
  cursor: pointer;
  font-size: 12px;
}
button:disabled,
fieldset:disabled {
  opacity: 0.55;
}
button:focus-visible,
input:focus-visible {
  outline: 2px solid var(--primary);
  outline-offset: 2px;
}
</style>
