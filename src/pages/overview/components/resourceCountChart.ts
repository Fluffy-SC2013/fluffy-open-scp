import type { EChartsCoreOption } from "echarts/core";
import { chartTooltip, escapeChartHtml, type chartTheme } from "@/components/charts/chartTheme";
import type { RankBar } from "./extensionStatsModel";
export function resourceCountOption(bars: RankBar[], label: string, locale: string, theme: ReturnType<typeof chartTheme>): EChartsCoreOption {
  const number = new Intl.NumberFormat(locale);
  const percent = (value: number) => `${number.format(Math.round(value * 10) / 10)}%`;
  return { animation: false, textStyle: { fontFamily: theme.font, fontSize: 12, color: theme.foreground },
    grid: { top: 6, left: 4, right: 104, bottom: 24, containLabel: true },
    tooltip: { ...chartTooltip(theme), trigger: 'item', formatter: (params: { dataIndex: number }) => {
      const bar = bars[params.dataIndex];
      return bar ? `<strong>${escapeChartHtml(bar.label)}</strong><div class="chart-tooltip-row"><span>${escapeChartHtml(label)}</span><strong>${number.format(bar.value)} · ${percent(bar.percent)}</strong></div>` : '';
    } },
    xAxis: { type: 'value', min: 0, minInterval: 1, splitNumber: 4, axisLine: { show: false }, axisTick: { show: false },
      axisLabel: { color: theme.muted, fontSize: 11 }, splitLine: { lineStyle: { color: theme.border, type: 'dashed' } } },
    yAxis: { type: 'category', inverse: true, data: bars.map(bar => bar.label), axisLine: { show: false }, axisTick: { show: false },
      axisLabel: { color: theme.foreground, fontSize: 12, width: 84, overflow: 'truncate' } },
    series: [{ type: 'bar', barMaxWidth: 14, showBackground: true, backgroundStyle: { color: theme.border, opacity: 0.35, borderRadius: 3 },
      data: bars.map(bar => ({ value: bar.value, itemStyle: { color: bar.color.startsWith('var(') ? theme.muted : bar.color, borderRadius: [0, 3, 3, 0] } })),
      label: { show: true, position: 'right', color: theme.muted, fontSize: 11,
        formatter: (params: { dataIndex: number }) => { const bar = bars[params.dataIndex]!; return `${number.format(bar.value)} · ${percent(bar.percent)}`; } },
      emphasis: { itemStyle: { opacity: 0.8 } } }],
  };
}
