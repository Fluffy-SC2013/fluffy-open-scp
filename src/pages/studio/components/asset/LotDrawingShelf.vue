<script setup lang="ts">
import { ref, onMounted } from "vue";
import { useI18n } from "vue-i18n";
import { tauriApi, isTauri } from "@/api";
import { command, type CodeTreeNode } from "@/api/tauri";
import {
  maskMatchesMeta,
  parseAuthoredLotMeta,
  type AuthoredLot,
} from "@/lib/lot-ground/authored";
import { base64ToRgba } from "@/lib/raster-editor/encoders";

const props = defineProps<{
  project: string;
  current: AuthoredLot | null;
  disabled: boolean;
}>();
const emit = defineEmits<{ open: [lot: AuthoredLot] }>();
const { t } = useI18n(),
  key = "studio.assetWorkbench.lotShelf.";
const folder = "assets/lot/library/";
type Item = { id: string; meta: AuthoredLot["meta"]; thumb: string };
const list = ref<Item[]>([]),
  name = ref(""),
  busy = ref(false),
  error = ref("");
function preview(lot: AuthoredLot) {
  const { width, height, colors } = lot.meta;
  const pixels = base64ToRgba(lot.mask);
  const canvas = document.createElement("canvas");
  const scale = 192 / Math.max(width, height);
  canvas.width = Math.max(1, Math.round(width * scale));
  canvas.height = Math.max(1, Math.round(height * scale));
  const ctx = canvas.getContext("2d")!;
  const image = ctx.createImageData(canvas.width, canvas.height);
  for (let i = 0; i < image.width * image.height; i++) {
    const x = Math.floor((((i % image.width) + 0.5) * width) / image.width),
      y =
        height -
        1 -
        Math.floor(
          ((Math.floor(i / image.width) + 0.5) * height) / image.height,
        );
    let rgb: number[] = [91, 125, 66];
    for (let c = 0; c < 4; c++)
      if (pixels[(y * width + x) * 4 + c] >= 128) rgb = colors[c];
    image.data.set([rgb[0], rgb[1], rgb[2], 255], 4 * i);
  }
  ctx.putImageData(image, 0, 0);
  return canvas.toDataURL();
}
async function run(action: () => Promise<void>) {
  if (busy.value) return;
  busy.value = true;
  error.value = "";
  try {
    await action();
  } catch (e) {
    error.value = t(key + "failed", { error: String(e) });
  } finally {
    busy.value = false;
  }
}
onMounted(() => {
  if (!isTauri()) return;
  void run(async () => {
    const tree = await tauriApi.workspace.codeTree(props.project);
    const paths: string[] = [];
    function visit(nodes: CodeTreeNode[]) {
      for (const node of nodes) {
        const path = node.relativePath.replaceAll("\\", "/");
        if (node.kind === "folder" && folder.startsWith(path + "/"))
          visit(node.children);
        if (
          path.startsWith(folder) &&
          /^[\da-f-]{36}\.json$/.test(path.slice(folder.length))
        )
          paths.push(path);
      }
    }
    visit(tree.entries);
    for (const path of paths) {
      const { content } = await tauriApi.workspace.codeReadText(
        props.project,
        path,
      );
      const meta = parseAuthoredLotMeta(content);
      if (!meta) continue;
      const { thumb } = JSON.parse(content);
      if (
        typeof thumb === "string" &&
        thumb.startsWith("data:image/png;base64,")
      )
        list.value.push({ meta, id: path.slice(folder.length, -5), thumb });
    }
  });
});
function store() {
  const current = props.current;
  if (!current || props.disabled) return;
  void run(async () => {
    const meta = {
      ...current.meta,
      name: name.value.trim() || current.meta.name,
    };
    const id = crypto.randomUUID(),
      thumb = preview(current);
    await command("code_flow", {
      request: {
        project: props.project,
        action: "write-asset",
        payload: { asset: folder + id + ".rgba", data: current.mask },
      },
    });
    await tauriApi.workspace.codeWriteText(
      props.project,
      folder + id + ".json",
      JSON.stringify({ ...meta, thumb }),
    );
    list.value.unshift({ id, meta, thumb });
    name.value = "";
  });
}
function open(item: Item) {
  void run(async () => {
    const { base64 } = (await command("code_flow", {
      request: {
        project: props.project,
        action: "read-asset",
        payload: { asset: folder + item.id + ".rgba" },
      },
    })) as { base64: string };
    if (!maskMatchesMeta(item.meta, base64)) throw Error(item.meta.name);
    emit("open", { meta: item.meta, mask: base64 });
  });
}
</script>
<template>
  <section class="shelf">
    <strong>{{ t(key + "title") }}</strong>
    <form v-if="current" @submit.prevent="store">
      <input
        v-model="name"
        maxlength="64"
        :aria-label="t(key + 'name')"
        :placeholder="t(key + 'name')"
      />
      <button :disabled="busy || disabled">{{ t(key + "save") }}</button>
    </form>
    <p v-if="error" role="alert">{{ error }}</p>
    <p v-else-if="!list.length">{{ t(key + "empty") }}</p>
    <div class="grid">
      <button
        v-for="item in list"
        :key="item.id"
        :disabled="busy || disabled"
        :title="t(key + 'open')"
        @click="open(item)"
      >
        <img :src="item.thumb" alt="" />
        <strong>{{ item.meta.name }}</strong>
        <small
          >{{ item.meta.size.join(" × ") }} m · {{ t(key + "open") }}</small
        >
      </button>
    </div>
  </section>
</template>
<style scoped>
.shelf {
  display: grid;
  gap: 10px;
  padding: 12px 0;
  font-size: var(--text-caption);
}
form {
  display: flex;
  gap: 6px;
}
input,
button {
  min-width: 0;
  padding: 6px;
  background: var(--surface-elevated);
  border: 1px solid var(--border);
  color: inherit;
  border-radius: 5px;
}
input {
  flex: 1;
}
button {
  cursor: pointer;
}
button:hover {
  border-color: var(--primary);
}
.grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 8px;
}
img {
  object-fit: contain;
  width: 100%;
  height: 100px;
}
strong,
small {
  display: block;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
small,
p {
  color: var(--muted-foreground);
}
</style>
