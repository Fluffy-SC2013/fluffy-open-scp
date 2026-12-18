<script setup lang="ts">
import { computed, defineAsyncComponent, ref, shallowRef } from "vue";
import { useI18n } from "vue-i18n";
import FSheet from "@/components/ui/FSheet.vue";
import type { RasterSchema } from "@/lib/raster-editor/schema";
import type { DecalSelection } from "./workbenchDecals";
import { projectDecal, thumbnail } from "./projectDecals";

const RasterEditor = defineAsyncComponent(() => import("@/components/raster/RasterEditor.vue"));
const library = defineModel<DecalSelection[]>({ required: true });
const props = defineProps<{ enabled?: boolean }>();
const emit = defineEmits<{ place: [value: DecalSelection] }>();
const { t } = useI18n();
const label = (key: string) => t("studio.assetWorkbench.decalArt." + key);
const profile = ref<"decal-sign" | "decal-graffiti" | null>(null);
const initial = shallowRef<RasterSchema>();
const error = ref(false);
const dirty = ref(false);
const cards = computed(() => library.value.map((item) => {
  try {
    const schema = item.source.artwork!;
    return { item, schema, url: thumbnail(schema) };
  } catch { return null; }
}));
function open(sign: boolean, source?: RasterSchema) {
  initial.value = source && JSON.parse(JSON.stringify(source));
  dirty.value = error.value = false;
  profile.value = sign ? "decal-sign" : "decal-graffiti";
}
function close() {
  if (!dirty.value || window.confirm(t("rasterEditor.text001"))) profile.value = null;
}
function save(schema: RasterSchema) {
  if (!props.enabled) return;
  try {
    const item = projectDecal(schema);
    library.value = [item, ...library.value];
    profile.value = null;
  } catch { error.value = true; }
}
function remove(index: number) {
  if (window.confirm(label("removeHint"))) library.value = library.value.filter((_, i) => i !== index);
}
</script>

<template>
  <section class="shelf">
    <strong>{{ label("title") }}</strong>
    <div class="buttons">
      <button :disabled="!enabled" @click="open(false)">{{ label("wall") }}</button>
      <button :disabled="!enabled" @click="open(true)">{{ label("neon") }}</button>
    </div>
    <small>{{ label("hint") }}</small>
    <div v-if="cards.length" class="cards">
      <article v-for="(card, index) in cards" :key="card?.item.id.instance ?? index">
        <template v-if="card">
          <button class="tile" :disabled="!enabled" :title="label('hint')"
            @pointerdown.left.prevent="emit('place', card.item)">
            <img draggable="false" :src="card.url" alt="" />
            {{ card.schema.name }}
          </button>
          <button :disabled="!enabled" @click="open(card.schema.profile === 'decal-sign', card.schema)">{{ label("copy") }}</button>
        </template>
        <small v-else>{{ label("invalid") }}</small>
        <button :disabled="!enabled" @click="remove(index)">{{ label("remove") }}</button>
      </article>
    </div>
    <FSheet :open="!!profile" :label="label('title')" width="100vw" :close-on-escape="false" @update:open="close">
      <div v-if="profile" class="sheet">
        <header><strong>{{ label("title") }}</strong>
          <span v-if="error" role="alert">{{ label("invalid") }}</span>
          <button @click="close">{{ label("back") }}</button>
        </header>
        <RasterEditor class="editor" mode="flow" locked-profile :initial-profile="profile"
          :initial-schema="initial" :apply-label="label('save')" :busy="!enabled" @dirty="dirty = $event" @schema="save" />
      </div>
    </FSheet>
  </section>
</template>

<style scoped>
.shelf, .sheet { display: flex; flex-direction: column; gap: 8px; }
.shelf { margin: 4px 0 16px; }
small { color: var(--muted-foreground); }
.buttons, .cards { display: grid; gap: 6px; grid-template-columns: repeat(2, minmax(0, 1fr)); }
button { color: inherit; background: var(--surface-elevated); border: 1px solid var(--border); border-radius: var(--radius-sm); padding: 6px; cursor: pointer; }
button:disabled { opacity: .5; cursor: default; }
button:hover:enabled { border-color: var(--primary); }
article { display: flex; flex-wrap: wrap; gap: 3px; }
article button { font-size: var(--text-caption); flex-grow: 1; }
.tile { width: 100%; cursor: grab; touch-action: none; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
img { display: block; width: 100%; height: 66px; object-fit: contain; pointer-events: none; background: #111a2c; margin-bottom: 4px; }
.sheet { height: 100%; min-height: 0; }
header { display: flex; align-items: center; gap: 12px; padding: 8px 14px; }
header button { margin-left: auto; }
[role="alert"] { color: var(--destructive); }
.editor { flex: 1; min-height: 0; }
</style>
