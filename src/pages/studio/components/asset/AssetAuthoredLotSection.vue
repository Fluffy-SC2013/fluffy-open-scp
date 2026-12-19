<script setup lang="ts">
import { rgbaToBase64 } from "@/lib/raster-editor/encoders";
import { computed, onMounted, ref, shallowRef, watch } from "vue";
import { useI18n } from "vue-i18n";
import { isTauri } from "@/api";
import FIcon from "@/components/extensions/FIcon.vue";
import FSheet from "@/components/ui/FSheet.vue";
import FStartupLoading from "@/components/ui/FStartupLoading.vue";
import LotDrawingShelf from "./LotDrawingShelf.vue";
import RasterEditor from "@/components/raster/RasterEditor.vue";
import RasterLotPreview from "@/components/raster/RasterLotPreview.vue";
import {
  authoredAlbedoDataUrl,
  authoredFromSchema,
  maskPngDataUrl, renderedMask,
  schemaFromAuthored,
  type AuthoredLot,
} from "@/lib/lot-ground/authored";
import type { RasterSchema } from "@/lib/raster-editor/schema";
import { prepareLotDrawing } from "@/lib/lot-ground/lotDrawing";
import type { LotModelProjection } from "@/components/raster/lotModelProjection";
import { loadAuthoredLot, saveAuthoredLot } from "./authoredLotStore";

/**
 * Lot 库顶部的自绘地面区：第 1 格"绘制"（空 3D 容器，点开全屏绘制 sheet），
 * 第 2 格为项目内已保存的自绘地面预览（点击重新编辑；已绑定时右上角标记）。
 * 关闭 sheet 即保存到 assets/lot/authored/。
 */
const props = defineProps<{
  project: string;
  editEnabled: boolean;
  editMode: "native" | "draft";
  bound: boolean;
  lotSize?: [number, number] | null;
  projection?: LotModelProjection | null;
}>();
const emit = defineEmits<{
  apply: [lot: AuthoredLot];
  saved: [lot: AuthoredLot];
}>();
const { t } = useI18n();

const authored = shallowRef<AuthoredLot | null>(null);
const sheetOpen = ref(false);
const sheetReady = ref(false);
const drawingSource = shallowRef<AuthoredLot | null>(null);
const initialSchema = shallowRef<RasterSchema | undefined>(undefined);
const editor = ref<InstanceType<typeof RasterEditor> | null>(null);
const editorDirty = ref(false);
const saving = ref(false);
const error = ref("");

onMounted(async () => {
  if (isTauri()) authored.value = await loadAuthoredLot(props.project);
});

const preview = computed(() => {
  const lot = authored.value;
  if (!lot) return null;
  const size = (props.bound ? props.lotSize : null) ?? lot.meta.size;
  const current = size === lot.meta.size ? lot : { ...lot, meta: { ...lot.meta, size } };
  return {
    lot: current,
    png: maskPngDataUrl(lot),
    raw: rgbaToBase64(renderedMask(lot)),
    albedo: authoredAlbedoDataUrl(lot),
    material: schemaFromAuthored(current).lot,
  };
});
const canApply = computed(() => props.editEnabled && props.editMode === "draft");
const cardSize = computed(() => preview.value?.lot.meta.size);

const fromShelf=ref(false);
function openSheet(lot: AuthoredLot | null, copy=false) {
  fromShelf.value=copy;
  if (sheetOpen.value) return;
  drawingSource.value = lot;
  initialSchema.value = undefined;
  sheetReady.value = false;
  editorDirty.value = false;
  error.value = "";
  sheetOpen.value = true;
}

watch(sheetOpen, (open, _, onCleanup) => {
  if (!open) return;
  // Paint the sheet before decoding the mask and mounting the canvas.
  let prepareFrame = 0;
  const openFrame = requestAnimationFrame(() => {
    prepareFrame = requestAnimationFrame(() => {
      const lot = drawingSource.value;
      try {
        initialSchema.value = lot
          ? prepareLotDrawing(schemaFromAuthored(lot), props.lotSize ?? lot.meta.size)
          : undefined;
        sheetReady.value = true;
      } catch (cause) {
        error.value = t("rasterEditor.ground.workbench.openFailed", { error: String(cause) });
      }
    });
  });
  onCleanup(() => {
    cancelAnimationFrame(openFrame);
    cancelAnimationFrame(prepareFrame);
  });
}, { flush: "post" });

function startDrawing() {
  openSheet(null);
}

function editAuthored() {
  const lot = authored.value;
  if (!lot) return;
  openSheet(lot);
}

/** 关闭或点"完成绘制"：有改动就保存；保存失败则保持 sheet 打开，避免丢稿。 */
async function finish(schema?: RasterSchema) {
  if (saving.value) return;
  const value = editorDirty.value || (schema && (!initialSchema.value || fromShelf.value))
    ? schema ?? editor.value?.snapshot()
    : null;
  if (value?.image) {
    if ((!drawingSource.value || fromShelf.value) && authored.value &&
        !window.confirm(t("rasterEditor.ground.workbench.replaceConfirm"))) {
      if (!schema) sheetOpen.value = false;
      return;
    }
    saving.value = true;
    error.value = "";
    try {
      const lot = authoredFromSchema(value);
      await saveAuthoredLot(props.project, lot);
      authored.value = lot;
      emit("saved", lot);
    } catch (cause) {
      error.value = t("rasterEditor.ground.workbench.saveFailed", { error: String(cause) });
      return;
    } finally {
      saving.value = false;
    }
  }
  sheetOpen.value = false;
}

function onSheetOpen(open: boolean) {
  if (!open) void finish();
}

function onStageKey(event: KeyboardEvent, action: () => void) {
  if (event.key === "Enter" || event.key === " ") {
    event.preventDefault();
    action();
  }
}
</script>

<template>
  <section class="authored-section" :aria-label="t('rasterEditor.ground.workbench.section')">
    <div class="authored-cards">
      <div class="lot-card">
        <div
          class="authored-stage draw-stage"
          role="button"
          tabindex="0"
          :title="t('rasterEditor.ground.workbench.drawHint')"
          @click="startDrawing"
          @keydown="onStageKey($event, startDrawing)"
        >
          <FIcon name="Pencil" :size="18" aria-label="" />
          <strong>{{ t("rasterEditor.ground.workbench.draw") }}</strong>
          <span>{{ t("rasterEditor.ground.workbench.drawHint") }}</span>
        </div>
      </div>
      <div v-if="preview" class="lot-card">
        <div
          class="authored-stage"
          role="button"
          tabindex="0"
          :title="t('rasterEditor.ground.workbench.edit')"
          :aria-label="t('rasterEditor.ground.workbench.edit')"
          @click="editAuthored"
          @keydown="onStageKey($event, editAuthored)"
        >
          <RasterLotPreview
            v-if="!sheetOpen"
            class="authored-preview"
            :raw="preview.raw"
            :png="preview.png"
            :width="preview.lot.meta.width"
            :height="preview.lot.meta.height"
            :meters-per-pixel="preview.lot.meta.metersPerPixel"
            :colors="preview.lot.meta.colors"
            :target="null"
            :material="preview.material"
            :texture="false"
            :albedo-png="preview.albedo"
          />
          <span
            v-if="bound"
            class="bound-tag"
            :title="t('rasterEditor.ground.workbench.boundHint')"
          >
            <FIcon name="Link" :size="10" aria-label="" />
            {{ t("rasterEditor.ground.workbench.bound") }}
          </span>
        </div>
        <div class="lot-card-meta">
          <span class="lot-card-name">{{ t("rasterEditor.ground.workbench.authoredName") }}</span>
          <span v-if="cardSize" class="lot-card-size">
            {{ Number(cardSize[0].toFixed(2)) }} × {{ Number(cardSize[1].toFixed(2)) }} m
          </span>
          <button
            type="button"
            class="lot-apply"
            :class="{ applied: bound }"
            :disabled="!canApply"
            :title="
              editMode !== 'draft'
                ? t('studio.assetWorkbench.lotApplyNativeHint')
                : t('studio.assetWorkbench.lotApplyDraftHint')
            "
            @click="emit('apply', preview.lot)"
          >
            <FIcon :name="bound ? 'Check' : 'Download'" :size="12" aria-label="" />
            {{ bound ? t("studio.assetWorkbench.lotApplied") : t("studio.assetWorkbench.lotApply") }}
          </button>
        </div>
      </div>
    </div>

    <LotDrawingShelf :project="project" :current="authored" :disabled="!canApply || saving" @open="openSheet($event,true)" />
    <FSheet
      :open="sheetOpen"
      :label="t('rasterEditor.ground.workbench.sheetTitle')"
      :close-on-escape="false"
      width="100vw"
      @update:open="onSheetOpen"
    >
      <div class="sheet-body">
        <header class="sheet-head">
          <strong>{{ t("rasterEditor.ground.workbench.sheetTitle") }}</strong>
          <p v-if="error" class="sheet-error" role="alert">{{ error }}</p>
          <button type="button" class="sheet-close" :disabled="saving" @click="finish()">
            <FIcon :name="saving ? 'Loader2' : 'X'" :size="14" aria-label="" />
            {{ saving ? t("rasterEditor.ground.workbench.saving") : t("rasterEditor.ground.workbench.close") }}
          </button>
        </header>
        <FStartupLoading v-if="sheetOpen && !sheetReady && !error" :label="t('common.loading')" />
        <RasterEditor
          v-if="sheetOpen && sheetReady"
          ref="editor"
          class="sheet-editor"
          mode="flow"
          initial-profile="lot-mask"
          locked-profile
          :initial-schema="initialSchema"
          :initial-lot-size="lotSize"
          :lot-projection="projection"
          :apply-label="t('rasterEditor.ground.workbench.finish')"
          :busy="saving"
          @dirty="editorDirty = $event"
          @schema="finish"
        />
      </div>
    </FSheet>
  </section>
</template>

<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.authored-section { flex: none; }
.authored-cards { display: grid; gap: var(--space-md); grid-template-columns: repeat(2, minmax(0, 1fr)); }
.lot-card { border: 1px solid var(--border); border-radius: var(--radius-sm); display: flex; flex-direction: column; gap: 5px; min-width: 0; padding: 5px; }
.authored-stage { background: #10192b; border: 1px solid var(--border); border-radius: var(--radius-sm); cursor: pointer; display: flex; flex-direction: column; height: 118px; overflow: hidden; position: relative; }
.authored-stage:hover, .authored-stage:focus-visible { border-color: var(--primary); outline: none; }
.authored-preview { pointer-events: none; }
.draw-stage { align-items: center; color: var(--muted-foreground); gap: var(--space-xs); justify-content: center; text-align: center; }
.draw-stage strong { color: var(--foreground); font-size: var(--text-caption); }
.draw-stage span { font-size: var(--text-micro); padding: 0 var(--space-sm); }
.draw-stage:hover { color: var(--primary); }
.bound-tag { align-items: center; background: color-mix(in srgb, var(--success) 85%, black); border-radius: 999px; color: white; display: inline-flex; font-size: var(--text-micro); gap: 3px; padding: 1px 7px; position: absolute; right: 5px; top: 5px; z-index: 1; }
.lot-card-meta { align-items: center; display: flex; gap: 5px; }
.lot-card-name { color: var(--foreground); flex: 1; font-size: var(--text-micro); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.lot-card-size { color: var(--muted-foreground); flex: none; font-size: var(--text-micro); font-variant-numeric: tabular-nums; }
.lot-apply { align-items: center; background: var(--surface-elevated); border: 1px solid var(--border); border-radius: var(--radius-sm); color: var(--foreground); cursor: pointer; display: inline-flex; flex: none; font: inherit; font-size: var(--text-micro); gap: 3px; min-height: 22px; padding: 0 var(--space-sm); white-space: nowrap; }
.lot-apply:hover:not(:disabled) { border-color: var(--primary); color: var(--primary); }
.lot-apply:disabled { cursor: not-allowed; opacity: 0.5; }
.lot-apply.applied { border-color: var(--success); color: var(--success); }
.sheet-body { display: flex; flex-direction: column; height: 100%; min-height: 0; }
.sheet-head { align-items: center; border-bottom: 1px solid var(--border); display: flex; flex: none; gap: var(--space-lg); padding: var(--space-md) var(--space-xl); }
.sheet-head strong { font-size: var(--text-body); }
.sheet-error { color: var(--danger); flex: 1; font-size: var(--text-caption); margin: 0; overflow-wrap: anywhere; }
.sheet-close { align-items: center; background: var(--surface-elevated); border: 1px solid var(--border); border-radius: var(--radius-sm); color: var(--foreground); cursor: pointer; display: inline-flex; font: inherit; font-size: var(--text-caption); gap: 5px; margin-left: auto; padding: 5px var(--space-md); }
.sheet-close:disabled { opacity: 0.6; }
.sheet-editor { flex: 1; min-height: 0; }
</style>
