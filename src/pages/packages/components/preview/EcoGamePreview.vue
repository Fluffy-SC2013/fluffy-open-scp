<script setup lang="ts">
import type { EcoGamePreview } from "@/api/tauri";
import { useI18n } from "vue-i18n";
defineProps<{ preview: EcoGamePreview }>();
const { t } = useI18n();
const hex = (value: number | null) => value == null ? "—" : `0x${value.toString(16).padStart(8, "0").toUpperCase()}`;
</script>
<template>
  <div class="ecogame-preview">
    <div class="meta"><span>{{ preview.data.typeName }}</span><span>{{ preview.data.totalLength.toLocaleString() }} B</span><span v-if="preview.data.decompressedLength">{{ preview.data.decompressedLength.toLocaleString() }} {{ t('package.ecogame.decompressed') }}</span></div>
    <div class="stats" v-if="preview.data.version != null">
      <div><b>{{ t('package.ecogame.version') }}</b><code>{{ preview.data.version }}</code></div><div><b>{{ t('package.ecogame.environment') }}</b><code>{{ hex(preview.data.environment) }}</code></div><div><b>{{ t('package.ecogame.maps') }}</b><code>{{ preview.data.mapCount }}</code></div><div><b>{{ t('package.ecogame.units') }}</b><code>{{ preview.data.unitCount }}</code></div><div><b>{{ t('package.ecogame.curves') }}</b><code>{{ preview.data.curveCount }}</code></div>
    </div>
    <p v-if="preview.data.error" class="notice">{{ preview.data.error }}</p>
    <section v-if="preview.data.tableWords.length"><h3>{{ t('package.ecogame.tableWords') }}</h3><pre>{{ preview.data.tableWords.map((v) => hex(v)).join(" ") }}</pre></section>
    <p v-if="!preview.data.exact" class="notice">{{ t('package.ecogame.partial') }}</p>
  </div>
</template>
<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.ecogame-preview{display:grid;gap: var(--space-lg)}.meta{display:flex;gap: var(--space-lg);color:var(--muted-foreground);font-size: var(--text-caption)}.stats{display:grid;grid-template-columns:repeat(auto-fit,minmax(140px,1fr));gap: var(--space-md)}.stats div{border:1px solid var(--border);border-radius: var(--radius-md);padding: var(--space-md);display:grid;gap: var(--space-xs)}.stats b{font-size: var(--text-caption)}.stats code{font-size: var(--text-body)}.notice{color:var(--warning);font-size: var(--text-caption)}.ecogame-preview pre{white-space:pre-wrap;word-break:break-all;background:var(--surface-elevated);padding: var(--space-lg);border-radius: var(--radius-md)}
</style>
