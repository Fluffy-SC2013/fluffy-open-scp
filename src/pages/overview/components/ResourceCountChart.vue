<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import type { EChartsType } from "echarts/core";
import { chartTheme } from "@/components/charts/chartTheme";
import { resourceCountOption } from "./resourceCountChart";
import type { RankBar } from "./extensionStatsModel";
const props = defineProps<{ bars: RankBar[] }>();
const { t, locale } = useI18n();
const host = ref<HTMLElement>();
const failed = ref(false);
let chart: EChartsType | undefined;
let resize: ResizeObserver | undefined;
let themeObserver: MutationObserver | undefined;
let disposed = false;
function render() {
  if (host.value && chart) {
    chart.dispatchAction({ type: 'hideTip' });
    chart.setOption(resourceCountOption(props.bars, t('home.fileCount'), locale.value, chartTheme(host.value)), true);
    chart.resize();
  }
}
onMounted(async () => {
  try {
    const { init } = await import('@/components/charts/echartsRuntime');
    if (disposed || !host.value) return;
    chart = init(host.value);
    render();
    resize = new ResizeObserver(() => chart?.resize());
    resize.observe(host.value);
    themeObserver = new MutationObserver(render);
    themeObserver.observe(document.documentElement, { attributes: true, attributeFilter: ['class', 'data-theme', 'style'] });
  } catch (error) {
    if (!disposed) { failed.value = true; console.error("OpenSCP resource chart failed", error); }
  }
});
watch([() => props.bars, locale], render, { deep: true, flush: 'post' });
onBeforeUnmount(() => { disposed = true; resize?.disconnect(); themeObserver?.disconnect(); chart?.dispose(); });
</script>
<template>
  <div class="resource-count-chart">
    <div ref="host" class="echart" :style="{ height: `${Math.max(144, bars.length * 24 + 36)}px` }" aria-hidden="true" />
    <p v-if="failed" role="status">{{ t('home.chartLoadFailed') }}</p>
    <ul :class="failed ? 'chart-fallback' : 'sr-only'" :aria-label="t('home.cardCountMix')"><li v-for="bar in bars" :key="bar.key">{{ bar.label }}: {{ bar.value.toLocaleString(locale) }} · {{ bar.percent.toFixed(1) }}%</li></ul>
  </div>
</template>
<style scoped>
/* Hallmark · Workbench · design.md */
.resource-count-chart, .echart { min-width: 0; width: 100%; }
p, .chart-fallback { color: var(--muted-foreground); font-size: var(--text-caption); }
</style>
