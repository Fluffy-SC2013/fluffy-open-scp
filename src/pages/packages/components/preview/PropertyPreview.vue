<script setup lang="ts">
import { computed, onScopeDispose, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import FIcon from "@/components/extensions/FIcon.vue";
import FEmpty from "@/components/extensions/FEmpty.vue";
import FSheet from "@/components/ui/FSheet.vue";
import type { PropertyPreview, Tgi } from "@/api/tauri";
import { tauriApi } from "@/api";
import { useToast } from "@/composables/useToast";
import { parseLotModelContainer } from "@/lib/three-gltf";
import { buildBuildingTextureSlotFiles } from "@/lib/building-texture-export";
import { isDecalAtlasGroup } from "@/lib/resource-types";
import PropertyViewer from "../property-editor-next/animation/AnimatedPropertyViewer.vue";
import DecalDictionaryGallery from "./DecalDictionaryGallery.vue";
import RoadAppearancePreview from "./RoadAppearancePreview.vue";
import SemanticCardView from "./SemanticCard.vue";
import FDropdown from "@/components/ui/FDropdown.vue";
import { command } from "@/api/tauri";

const props = defineProps<{ preview: PropertyPreview }>();
const { t } = useI18n();
const editorOpen = ref(false);
/** 通用编辑占位 sheet（非 3D 资源用）。 */
const editOpen = ref(false);

/**
 * 带三维模型的 property 家族（semantic id，后端 sc-properties::semantic）：
 * Unit = lot/建筑的 LOD1~4 引用；Agent / AgentVehicleModel = 载具模型引用。
 * 属性编辑器（3D 视口）只对这些家族开放，其余走通用编辑入口。
 */
const MESH_SEMANTIC_IDS = new Set(["unit", "agent", "agent-vehicle-model"]);
const hasMesh = computed(() =>
  MESH_SEMANTIC_IDS.has(props.preview.semantic?.id ?? ""),
);
/**
 * 六槽贴图探测（用户指令 2026-11-05）：`unit` 分类并不等于建筑资产，部分
 * unit 没有六槽贴图。工具下拉只在这个 property 的 LOD 模型真的带六槽
 * （slot1 tint + slot4 palette）时显影；探测同时缓存解析好的 LOD 身份，
 * 导出时不再二次读包。探测失败一律视为"无六槽"，不影响 unit 标签本身
 * （分类标签由 `preview.semantic` 渲染，与本探测无关）。
 */
type SixSlotProbe = {
  state: "probing" | "ready" | "absent";
  lod?: { packageId: number; tgi: Tgi };
};
const sixSlotProbe = ref<SixSlotProbe>({ state: "probing" });
const hasSixSlotTextures = computed(() => sixSlotProbe.value.state === "ready");
const probeKey = computed(
  () =>
    `${props.preview.packageId}:${props.preview.tgi.typeId}:${props.preview.tgi.group}:${props.preview.tgi.instance}`,
);
let probeRequest = 0;
onScopeDispose(() => { probeRequest++; });
async function probeSixSlotTextures() {
  const request = ++probeRequest;
  sixSlotProbe.value = { state: "probing" };
  try {
    const session = await tauriApi.packages.readLotEditorSession(
      props.preview.packageId,
      props.preview.tgi,
    );
    if (request !== probeRequest) return;
    const lod = session?.modelLods?.find((entry) => entry !== null);
    if (!lod) {
      if (request === probeRequest) sixSlotProbe.value = { state: "absent" };
      return;
    }
    const buffer = await tauriApi.packages.readLotModelMeshes(
      lod.packageId,
      lod.tgi,
    );
    if (request !== probeRequest) return;
    const payload = parseLotModelContainer(buffer);
    const hasSlots = payload.materials.some(
      (material) =>
        (material.tintPng?.byteLength ?? 0) > 0 &&
        (material.palettePng?.byteLength ?? 0) > 0,
    );
    if (request !== probeRequest) return;
    sixSlotProbe.value = hasSlots
      ? { state: "ready", lod: { packageId: lod.packageId, tgi: lod.tgi } }
      : { state: "absent" };
  } catch {
    if (request === probeRequest) sixSlotProbe.value = { state: "absent" };
  }
}
watch(probeKey, () => void probeSixSlotTextures(), { immediate: true });

const textureExportBusy = ref(false);
const textureExportOpen = ref(false);
const textureExportDirectory = ref("");
const textureExportError = ref("");
function openTextureExportDialog() {
  textureExportError.value = "";
  textureExportOpen.value = true;
}
async function chooseTextureExportDirectory() {
  const path = await tauriApi.workspace.pickDirectory();
  if (path) textureExportDirectory.value = path;
}
function bytesToBase64(bytes: Uint8Array<ArrayBuffer>): string {
  let binary = "";
  for (let offset = 0; offset < bytes.length; offset += 0x8000)
    binary += String.fromCharCode(...bytes.subarray(offset, offset + 0x8000));
  return btoa(binary);
}
async function confirmBuildingTextureExport() {
  if (textureExportBusy.value || !hasSixSlotTextures.value || !textureExportDirectory.value)
    return;
  const probed = sixSlotProbe.value.lod;
  if (!probed) return;
  textureExportBusy.value = true;
  textureExportError.value = "";
  try {
    const buffer = await tauriApi.packages.readLotModelMeshes(
      probed.packageId,
      probed.tgi,
    );
    const payload = parseLotModelContainer(buffer);
    const files = buildBuildingTextureSlotFiles(
      payload,
      `0x${props.preview.tgi.instance.toString(16).padStart(8, "0")}`,
    );
    const separator = /[\\/]$/.test(textureExportDirectory.value) ? "" : "\\";
    for (const file of files) {
      await command("write_export_file", {
        request: { path: `${textureExportDirectory.value}${separator}${file.filename}`, dataBase64: bytesToBase64(file.bytes) },
      });
    }
    textureExportOpen.value = false;
  } catch (error) {
    textureExportError.value = error instanceof Error ? error.message : String(error);
  } finally {
    textureExportBusy.value = false;
  }
}

/**
 * 导出 .blend：后端把同一份 LOTM 载荷（网格 + 六槽贴图）交给 Blender
 * 组装成可编辑场景。与六槽导出并行放在同一个工具下拉里。
 */
const blendExportBusy = ref(false);
const toast = useToast();
async function exportBlendFile() {
  if (blendExportBusy.value) return;
  const probed = sixSlotProbe.value.lod;
  if (!probed) return;
  const assetName = `0x${props.preview.tgi.instance
    .toString(16)
    .padStart(8, "0")}`;
  const path = await tauriApi.packages.saveFile(`${assetName}.blend`, "blend");
  if (!path) return;
  blendExportBusy.value = true;
  try {
    await tauriApi.packages.exportLotModelBlend(
      probed.packageId,
      probed.tgi,
      path,
      assetName,
    );
    toast.success(t("package.exportBlendDone", { path }));
  } catch (error) {
    toast.error(error instanceof Error ? error.message : String(error));
  } finally {
    blendExportBusy.value = false;
  }
}

/** Decal Dictionary（贴花图鉴）用相册取代属性表。 */
const isDecalDictionary = computed(() =>
  isDecalAtlasGroup(props.preview.tgi.group) ||
  props.preview.semantic?.id === "decal-atlas",
);
/** 命中专属预览卡家族（后端 extract_semantic_card）。 */
const semanticCard = computed(() => props.preview.card ?? null);
const showCard = ref(true);
const isRoadAppearance = computed(() => props.preview.tgi.typeId === 0x00B1B104 && props.preview.tgi.group === 0x09558B7E);
const showRoadAppearance = ref(false);
watch(probeKey, () => { showRoadAppearance.value = false; });
watch(
  () => [props.preview.packageId, props.preview.tgi] as const,
  () => {
    showCard.value = true;
  },
  { deep: true },
);
/** 贴花相册的 视图：gallery | table。 */
const view = ref<"gallery" | "table">("gallery");
watch(
  isDecalDictionary,
  (value) => {
    view.value = value ? "gallery" : "table";
  },
  { immediate: true },
);

function hashLabel(hash: number) {
  return `0x${hash.toString(16).padStart(8, "0").toUpperCase()}`;
}
</script>

<template>
  <div class="structured-preview">
    <div class="preview-toolbar" role="toolbar" :aria-label="t('roadAsset.appearance.propertyToolbar')">
      <button type="button" disabled>
        <FIcon name="Plus" :size="13" aria-label="" />{{
          $t("package.toolbarAddProperty")
        }}
      </button>
      <button type="button" :disabled="hasMesh" @click="editOpen = true">
        <FIcon name="Pencil" :size="13" aria-label="" />{{
          $t("package.toolbarEdit")
        }}
      </button>
      <button type="button" disabled>
        <FIcon name="ListTree" :size="13" aria-label="" />{{
          $t("package.toolbarViewChildren")
        }}
      </button>
      <!-- 属性编辑器（3D 视口）仅对带模型的 property 家族显示——非单元
           property（动作/任务、模型包装等）入口直接隐藏而非置灰
           （2026-10-06 用户口径）。 -->
      <button
        v-if="hasMesh"
        type="button"
        :aria-label="$t('package.propertyEditor')"
        @click="editorOpen = true"
      >
        <FIcon name="SquarePen" :size="13" aria-label="" />{{
          $t("package.propertyViewer")
        }}
      </button>
      <!-- 工具下拉按"确有六槽贴图"显影（探测见 probeSixSlotTextures）；
           unit 分类标签本身不受影响。 -->
      <FDropdown v-if="hasSixSlotTextures" :width="210">
        <template #trigger>
          <button type="button" :disabled="textureExportBusy || blendExportBusy">
            <FIcon
              :name="textureExportBusy || blendExportBusy ? 'Loader2' : 'Wrench'"
              :size="13"
              aria-label=""
            />{{ $t("package.toolbarTools") }}
            <FIcon name="ChevronDown" :size="11" aria-label="" />
          </button>
        </template>
        <button type="button" :disabled="textureExportBusy" @click="openTextureExportDialog">
          <FIcon name="Download" :size="13" aria-label="" />
          {{ $t("package.exportBuildingTextures") }}
        </button>
        <button type="button" :disabled="blendExportBusy" @click="exportBlendFile">
          <FIcon :name="blendExportBusy ? 'Loader2' : 'Box'" :size="13" aria-label="" />
          {{ $t("package.exportBlendFile") }}
        </button>
      </FDropdown>
      <button v-else type="button" disabled>
        <FIcon name="Wrench" :size="13" aria-label="" />{{ $t("package.toolbarTools") }}
        <FIcon name="ChevronDown" :size="11" aria-label="" />
      </button>
      <button
        v-if="isDecalDictionary"
        type="button"
        :aria-pressed="view === 'gallery'"
        @click="view = view === 'gallery' ? 'table' : 'gallery'"
      >
        <FIcon
          :name="view === 'gallery' ? 'ListTree' : 'Image'"
          :size="13"
          aria-label=""
        />{{
          view === "gallery"
            ? $t("decal.switchTable")
            : $t("decal.switchGallery")
        }}
      </button>
      <button
        v-else-if="isRoadAppearance"
        type="button"
        :aria-pressed="showRoadAppearance"
        @click="showRoadAppearance = !showRoadAppearance"
      >
        <FIcon :name="showRoadAppearance ? 'ListTree' : 'Box'" :size="13" aria-label="" />
        {{ showRoadAppearance ? t("package.card.viewTable") : t("roadAsset.appearance.view3d") }}
      </button>
      <button
        v-else-if="semanticCard"
        type="button"
        :aria-pressed="showCard"
        @click="showCard = !showCard"
      >
        <FIcon
          :name="showCard ? 'ListTree' : 'LayoutDashboard'"
          :size="13"
          aria-label=""
        />{{
          showCard ? $t("package.card.viewTable") : $t("package.card.viewCard")
        }}
      </button>
    </div>
    <PropertyViewer
      v-model:open="editorOpen"
      :package-id="preview.packageId"
      :tgi="preview.tgi"
    />
    <FSheet v-model:open="editOpen" :label="$t('package.resourceEdit')">
      <div class="edit-sheet-body">
        <FEmpty
          icon-name="Pencil"
          variant="compact"
          :title="$t('package.editSheetPlaceholderTitle')"
          :desc="$t('package.editSheetPlaceholderDesc')"
        />
      </div>
    </FSheet>
    <FSheet v-model:open="textureExportOpen" :label="$t('package.exportBuildingTextures')" width="min(520px, 92vw)">
      <div class="texture-export-dialog">
        <div class="texture-export-heading"><FIcon name="Download" :size="20" aria-label="" /><div><h3>{{ $t("package.exportBuildingTextures") }}</h3><p>{{ $t("package.exportBuildingTexturesHint") }}</p></div></div>
        <label class="texture-export-label" for="texture-export-directory">{{ $t("package.exportDirectory") }}</label>
        <div class="texture-export-path-row"><input id="texture-export-directory" v-model="textureExportDirectory" type="text" :placeholder="$t('package.exportDirectoryPlaceholder')" /><button type="button" class="texture-export-secondary" @click="chooseTextureExportDirectory">{{ $t("package.chooseDirectory") }}</button></div>
        <p v-if="textureExportError" class="texture-export-error" role="alert">{{ textureExportError }}</p>
        <div class="texture-export-actions"><button type="button" class="texture-export-secondary" @click="textureExportOpen = false">{{ $t("common.cancel") }}</button><button type="button" class="texture-export-primary" :disabled="textureExportBusy || !textureExportDirectory" @click="confirmBuildingTextureExport"><FIcon :name="textureExportBusy ? 'Loader2' : 'Download'" :size="14" aria-label="" />{{ textureExportBusy ? $t("common.loading") : $t("package.export") }}</button></div>
      </div>
    </FSheet>
    <DecalDictionaryGallery
      v-if="isDecalDictionary && view === 'gallery'"
      :package-id="preview.packageId"
      :tgi="preview.tgi"
    />
    <RoadAppearancePreview
      v-else-if="isRoadAppearance && showRoadAppearance"
      :key="probeKey"
      :package-id="preview.packageId"
      :tgi="preview.tgi"
    />
    <SemanticCardView
      v-else-if="semanticCard && showCard && !isDecalDictionary && !isRoadAppearance"
      :card="semanticCard"
      :package-id="preview.packageId"
    />
    <div v-else class="structured-table-wrap">
      <table class="structured-table">
        <thead>
          <tr>
            <th scope="col" class="prop-name-heading">{{ $t("package.propertyColumn") }}</th>
            <th scope="col">{{ $t("package.valueColumn") }}</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="entry in preview.entries" :key="entry.hash">
            <td class="prop-name">
              <span :title="entry.name ?? hashLabel(entry.hash)">{{
                entry.name ?? hashLabel(entry.hash)
              }}</span>
              <small
                >{{ entry.typeName
                }}<template v-if="entry.arrayLen !== null"
                  >[{{ entry.arrayLen }}]</template
                ></small
              >
            </td>
            <td class="prop-value">
              {{ entry.value || (entry.arrayLen === null ? "—" : "") }}
            </td>
          </tr>
        </tbody>
      </table>
      <p v-if="!preview.entries.length" class="empty-hint">
        {{ $t("package.noPreview") }}
      </p>
    </div>
  </div>
</template>

<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.structured-preview {
  display: flex;
  flex-direction: column;
  gap: var(--space-md);
  min-width: 0;
}
.preview-toolbar {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-xs);
}
.preview-toolbar button {
  align-items: center;
  background: var(--surface-elevated);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  color: var(--muted-foreground);
  cursor: pointer;
  display: inline-flex;
  font: inherit;
  font-size: var(--text-caption);
  gap: 5px;
  min-height: 28px;
  padding: 0 9px;
}
.preview-toolbar button:hover:not(:disabled) {
  background: var(--surface-hover);
  color: var(--foreground);
}
.preview-toolbar button:disabled {
  cursor: not-allowed;
  opacity: 0.6;
}
.edit-sheet-body {
  align-content: center;
  display: grid;
  flex: 1;
  justify-items: center;
  padding: var(--space-xl);
}
.texture-export-dialog { display: grid; gap: var(--space-xl); padding: 22px; }
.texture-export-heading { align-items: flex-start; display: flex; gap: var(--space-lg); }
.texture-export-heading > svg { color: var(--primary); flex: none; margin-top: 2px; }
.texture-export-heading h3 { font-size: var(--text-section); margin: 0; }
.texture-export-heading p { color: var(--muted-foreground); font-size: var(--text-caption); line-height: 1.5; margin: 6px 0 0; }
.texture-export-label { color: var(--muted-foreground); font-size: var(--text-caption); }
.texture-export-path-row { display: flex; gap: var(--space-md); }
.texture-export-path-row input { background: var(--surface-elevated); border: 1px solid var(--border); border-radius: var(--radius-sm); color: var(--foreground); flex: 1; font: inherit; font-size: var(--text-caption); min-width: 0; padding: 9px var(--space-md); }
.texture-export-secondary, .texture-export-primary { align-items: center; border: 1px solid var(--border); border-radius: var(--radius-sm); cursor: pointer; display: inline-flex; font: inherit; font-size: var(--text-caption); gap: var(--space-sm); justify-content: center; min-height: 34px; padding: 0 var(--space-lg); }
.texture-export-secondary { background: var(--surface-elevated); color: var(--foreground); }
.texture-export-primary { background: var(--primary); border-color: var(--primary); color: var(--primary-foreground); }
.texture-export-primary:disabled { cursor: not-allowed; opacity: 0.55; }
.texture-export-actions { display: flex; gap: var(--space-md); justify-content: flex-end; }
.texture-export-error { color: var(--danger); font-size: var(--text-caption); margin: 0; }
/* compact 变体上图标再缩一圈（52px 圆 → 40px）；FEmpty 内部以
   内联 style 固定 svg 尺寸，需 !important 才能覆盖 */
.edit-sheet-body :deep(.f-empty-icon) {
  height: 40px;
  width: 40px;
}
.edit-sheet-body :deep(.f-empty-icon svg) {
  height: 20px !important;
  width: 20px !important;
}
.structured-table-wrap {
  background: var(--surface-elevated);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  max-height: 420px;
  overflow: auto;
  min-height: 240px;
}
.structured-table {
  border-collapse: collapse;
  font-size: var(--text-caption);
  table-layout: fixed;
  text-align: start;
  width: 100%;
}
.structured-table th {
  border-bottom: 1px solid var(--border);
  color: var(--muted-foreground);
  font-size: var(--text-micro);
  letter-spacing: 0.06em;
  padding: 9px var(--space-md);
  position: sticky;
  text-transform: uppercase;
  top: 0;
  background: var(--surface-elevated);
  text-align: start;
}
.structured-table td {
  border-top: 1px solid color-mix(in srgb, var(--border) 45%, transparent);
  padding: var(--space-md) var(--space-md);
  vertical-align: top;
}
.structured-table .prop-name-heading {
  width: 34%;
}
.prop-name span {
  color: var(--foreground);
  display: block;
  font-weight: 600;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.prop-name small {
  color: var(--subtle-foreground);
  font-size: var(--text-micro);
}
.prop-value {
  color: var(--muted-foreground);
  overflow-wrap: anywhere;
  white-space: pre-wrap;
}
.empty-hint {
  color: var(--subtle-foreground);
  font-size: var(--text-caption);
  padding: 26px var(--space-lg);
  text-align: center;
}
</style>
