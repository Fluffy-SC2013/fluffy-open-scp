<script setup lang="ts">
import { useI18n } from "vue-i18n";
import AssetAuthoredLotSection from "./AssetAuthoredLotSection.vue";
import type { AuthoredLot } from "@/lib/lot-ground/authored";
import type { LotModelProjection } from "@/components/raster/lotModelProjection";
const { t } = useI18n();
defineProps<{
  project: string;
  editEnabled: boolean;
  editMode: "native" | "draft";
  /** 当前地块绑定的是自绘地面。 */
  authoredBound: boolean;
  allowNativeGround?: boolean;
  lotSize?: [number, number] | null;
  projection?: LotModelProjection | null;
}>();
const emit = defineEmits<{
  applyAuthored: [lot: AuthoredLot];
  authoredSaved: [lot: AuthoredLot];
}>();
</script>

<template>
  <div
    class="lot-library"
    :aria-label="t('studio.assetWorkbench.lotLibraryTab')"
  >
    <AssetAuthoredLotSection
      :project="project"
      :edit-enabled="editEnabled"
      :edit-mode="allowNativeGround ? 'draft' : editMode"
      :bound="authoredBound"
      :lot-size="lotSize"
      :projection="projection"
      @apply="emit('applyAuthored', $event)"
      @saved="emit('authoredSaved', $event)"
    />
  </div>
</template>
<style scoped>
.lot-library {
  overflow: auto;
  min-height: 0;
  flex: 1;
}
</style>
