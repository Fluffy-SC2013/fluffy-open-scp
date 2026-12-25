export const DAY_MS = 86_400_000;
export interface ActivityDay { dayStartMs: number; created: number; updated: number }
export interface CalendarDay { time: number; inYear: boolean; created: number; updated: number; total: number | null; level: number }
export function activityYears(days: ActivityDay[], fallbackYear: number): number[] {
  return [...new Set(days.map(day => new Date(day.dayStartMs).getUTCFullYear()))].sort((a, b) => b - a).concat(days.length ? [] : [fallbackYear]);
}
/** UTC buckets match mod_project_stats. Missing buckets are unknown, never zero. */
export function activityCalendar(days: ActivityDay[], year: number) {
  const known = new Map(days.map(day => [Math.floor(day.dayStartMs / DAY_MS) * DAY_MS, day]));
  const first = Date.UTC(year, 0, 1), last = Date.UTC(year, 11, 31);
  const start = first - new Date(first).getUTCDay() * DAY_MS;
  const end = last + (6 - new Date(last).getUTCDay()) * DAY_MS;
  const entries = [...known.entries()].filter(([time]) => time >= first && time <= last);
  const max = Math.max(0, ...entries.map(([, day]) => day.created + day.updated));
  const cells: CalendarDay[] = [];
  for (let time = start; time <= end; time += DAY_MS) {
    const day = known.get(time), total = day ? day.created + day.updated : null;
    cells.push({ time, inYear: time >= first && time <= last, created: day?.created ?? 0, updated: day?.updated ?? 0,
      total, level: total === null ? -1 : total === 0 ? 0 : Math.min(4, Math.ceil(total / Math.max(1, max) * 4)) });
  }
  return { cells, weeks: cells.length / 7, start, total: entries.reduce((sum, [, day]) => sum + day.created + day.updated, 0),
    active: entries.filter(([, day]) => day.created + day.updated > 0).length, max, covered: entries.length };
}
