/** Resolve tokens at render time: canvas cannot interpret CSS custom properties. */
export function chartTheme(element: HTMLElement) {
  const styles = getComputedStyle(element);
  const color = (name: string) => styles.getPropertyValue(name).trim();
  return { foreground: color('--foreground'), muted: color('--muted-foreground'), border: color('--border'),
    surface: color('--surface-elevated') || color('--surface'), font: styles.fontFamily };
}
export function chartTooltip(theme: ReturnType<typeof chartTheme>) {
  return { renderMode: 'html' as const, className: 'ide-chart-tooltip', appendTo: 'body',
    backgroundColor: theme.surface, borderColor: theme.border, borderWidth: 1, padding: [8, 10],
    textStyle: { color: theme.foreground, fontSize: 12, fontFamily: theme.font },
    extraCssText: 'border-radius:4px;box-shadow:var(--shadow-md);line-height:18px;max-width:calc(100vw - 16px);' };
}
export function escapeChartHtml(value: string): string {
  return value.replace(/[&<>"']/g, char => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[char]!);
}
