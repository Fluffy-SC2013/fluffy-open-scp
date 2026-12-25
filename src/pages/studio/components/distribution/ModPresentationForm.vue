<script setup lang="ts">
import { computed, onBeforeUnmount, shallowRef, watch } from "vue";
import { useI18n } from "vue-i18n";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import ModArtworkEditor from "./ModArtworkEditor.vue";
import { useToast } from "@/composables/useToast";
import type { ModPresentation } from "@/api/distribution";
const props = defineProps<{ project: string; disabled: boolean }>();
const model = defineModel<ModPresentation>({ required: true });
const emit = defineEmits<{ busy: [value: boolean] }>();
const { t } = useI18n();
const toast = useToast();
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
    if (kind === "gallery" && paths.length + model.value.gallery.length > 32) {
      toast.warning(t("distribution.galleryLimit"));
      return;
    }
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
    if (ticket === sequence) {
      error.value = true;
      toast.error(t("distribution.artworkFailed"));
    }
  } finally {
    busy.value = false;
    emit("busy", false);
  }
}
</script>
<template>
  <fieldset class="ui-subsection mod-artwork" :disabled="disabled || busy">
    <legend class="sr-only">{{ t("distribution.artworkTitle") }}</legend>
    <div class="ui-subsection-head">
      <div>
        <h3>{{ t("distribution.artworkTitle") }}</h3>
        <p>{{ t("distribution.artworkHint") }}</p>
      </div>
    </div>
    <ModArtworkEditor
      v-model="model"
      :previews="previews"
      :project="project"
      @upload="upload"
    />
  </fieldset>
  <p v-if="busy" class="ui-hint" role="status">
    {{ t("distribution.uploading") }}
  </p>
  <p v-if="error" class="ui-error" role="alert">
    {{ t("distribution.artworkFailed") }}
  </p>
</template>
<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
/* fieldset keeps native group-disabling; the shared subsection owns the chrome. */
.mod-artwork {
  margin: 0;
  min-inline-size: 0;
  padding-bottom: 0;
  padding-inline: 0;
  padding-top: var(--space-xl);
}
</style>
