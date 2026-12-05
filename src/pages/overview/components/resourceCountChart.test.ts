import { expect, it } from "vitest";
import { resourceCountOption } from "./resourceCountChart";
import { escapeChartHtml } from "@/components/charts/chartTheme";
it("plots actual resource counts, with the shared tooltip appearance", () => {
  const option = resourceCountOption([{ key: 'rw4', label: 'rw4', value: 700, percent: 70, color: '#0878fe' }], 'Files', 'en-US', { foreground: '#fff', muted: '#aaa', border: '#333', surface: '#222', font: 'Arial' });
  expect(option).toMatchObject({ xAxis: { type: 'value', minInterval: 1 }, yAxis: { data: ['rw4'] }, series: [{ data: [{ value: 700 }] }], tooltip: { className: 'ide-chart-tooltip', appendTo: 'body', backgroundColor: '#222', textStyle: { color: '#fff', fontSize: 12 } } });
});
it("escapes untrusted extension labels in HTML tooltips", () => {
  expect(escapeChartHtml('<img src=x onerror="x">&')).toBe('&lt;img src=x onerror=&quot;x&quot;&gt;&amp;');
});
