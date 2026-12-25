<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import { activityCalendar, activityYears, DAY_MS, type ActivityDay, type CalendarDay } from "./activityCalendar";
const props = defineProps<{ days: ActivityDay[] }>();
const { t, locale } = useI18n();
const years = computed(() => activityYears(props.days, new Date().getUTCFullYear()));
const year = ref(years.value[0]!);
watch(years, value => { if (!value.includes(year.value)) year.value = value[0]!; });
const calendar = computed(() => activityCalendar(props.days, year.value));
const selected = ref<number | null>(null);
const focusTime = computed(() => selected.value ?? [...calendar.value.cells].reverse().find(day => day.inYear && day.total !== null)?.time ?? Date.UTC(year.value, 0, 1));
const selectedDay = computed(() => calendar.value.cells.find(day => day.time === focusTime.value));
watch(year, () => { selected.value = null; });
const date = (time: number) => new Intl.DateTimeFormat(locale.value, { year: "numeric", month: "long", day: "numeric", timeZone: "UTC" }).format(time);
const describe = (day: CalendarDay) => `${date(day.time)} · ${day.total === null ? t('studio.dashboard.activityUnknown') : `${t('studio.dashboard.created')} ${day.created} / ${t('studio.dashboard.updated')} ${day.updated}`}`;
const months = computed(() => Array.from({ length: 12 }, (_, month) => ({
  label: new Intl.DateTimeFormat(locale.value, { month: "short", timeZone: "UTC" }).format(Date.UTC(year.value, month, 1)),
  column: Math.floor((Date.UTC(year.value, month, 1) - calendar.value.start) / (DAY_MS * 7)) + 1,
})));
const weekdays = computed(() => [1, 3, 5].map(day => ({ day, label: new Intl.DateTimeFormat(locale.value, { weekday: "short", timeZone: "UTC" }).format(Date.UTC(2026, 10, day + 1)) })));
const tip = ref<{ text: string; x: number; y: number } | null>(null);
function show(day: CalendarDay, event: MouseEvent | FocusEvent) {
  const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
  tip.value = { text: describe(day), x: Math.max(8, Math.min(rect.left, window.innerWidth - 288)), y: Math.max(8, rect.top - 40) };
}
function navigate(event: KeyboardEvent, day: CalendarDay) {
  const offset: Record<string, number> = { ArrowLeft: -7, ArrowRight: 7, ArrowUp: -1, ArrowDown: 1 };
  if (!(event.key in offset)) return;
  event.preventDefault();
  const target = day.time + offset[event.key]! * DAY_MS;
  if (!calendar.value.cells.some(cell => cell.time === target && cell.inYear)) return;
  selected.value = target;
  const grid = (event.currentTarget as HTMLElement).closest('.contribution-grid');
  (grid?.querySelector(`[data-time="${target}"]`) as HTMLElement | null)?.focus();
}
</script>
<template>
  <div class="contributions">
    <div class="calendar-summary"><strong>{{ t('studio.dashboard.contributionsCount', { n: calendar.total }) }}</strong><span>· {{ year }}</span></div>
    <div class="calendar-layout">
      <div class="calendar-scroll">
        <div class="calendar-body" :style="{ '--weeks': calendar.weeks }">
          <div class="month-labels"><span v-for="month in months" :key="month.column" :style="{ gridColumn: month.column }">{{ month.label }}</span></div>
          <div class="weekday-labels" aria-hidden="true"><span v-for="day in weekdays" :key="day.day" :style="{ gridRow: day.day + 1 }">{{ day.label }}</span></div>
          <div class="contribution-grid" :aria-label="t('studio.dashboard.contributionsTitle')">
            <template v-for="day in calendar.cells" :key="day.time">
              <button v-if="day.inYear" type="button" class="contribution-cell" :class="`level-${day.level}`" :data-time="day.time" :data-activity-day="day.total !== null ? '' : undefined" :data-level="day.level" :tabindex="day.time === focusTime ? 0 : -1" :aria-label="describe(day)" :aria-pressed="day.time === selected" @click="selected = day.time" @keydown="navigate($event, day)" @mouseenter="show(day, $event)" @mouseleave="tip = null" @focus="show(day, $event)" @blur="tip = null" />
              <span v-else />
            </template>
          </div>
        </div>
      </div>
      <div class="year-rail" :aria-label="t('studio.dashboard.activityYear')"><button v-for="option in years" :key="option" type="button" :aria-pressed="option === year" @click="year = option">{{ option }}</button></div>
    </div>
    <div class="calendar-foot"><span>{{ t('studio.dashboard.activitySummary', { n: calendar.active, max: calendar.max }) }}</span><div class="intensity-legend" :aria-label="t('studio.dashboard.contributionsSub')"><span>{{ t('studio.dashboard.less') }}</span><i v-for="level in 5" :key="level" class="contribution-cell" :class="`level-${level - 1}`" /><span>{{ t('studio.dashboard.more') }}</span></div></div>
    <p v-if="selectedDay" class="selected-day">{{ describe(selectedDay) }}</p>
    <p class="coverage-note">{{ t('studio.dashboard.activityCoverage', { n: calendar.covered }) }}</p>
    <Teleport to="body"><div v-if="tip" class="ide-chart-tooltip calendar-tooltip" :style="{ left: `${tip.x}px`, top: `${tip.y}px` }" role="tooltip">{{ tip.text }}</div></Teleport>
  </div>
</template>
<style scoped>
/* Hallmark · Workbench · design.md */
.contributions { display: grid; gap: 12px; min-width: 0; }
.calendar-summary { display: flex; gap: 6px; color: var(--muted-foreground); font-size: var(--text-caption); }
.calendar-summary strong { color: var(--foreground); font-weight: 600; }
.calendar-layout { display: flex; gap: 12px; min-width: 0; }
.calendar-scroll { flex: 1; min-width: 0; overflow-x: auto; padding-bottom: 3px; container-type: inline-size; }
.calendar-body { --cell: clamp(8px, calc((100cqi - 40px - (var(--weeks) - 1) * 3px) / var(--weeks)), 14px); --gap: 3px; min-width: 540px; display: grid; grid-template-columns: 34px 1fr; grid-template-rows: 22px auto; column-gap: 6px; }
.month-labels { grid-column: 2; display: grid; grid-template-columns: repeat(var(--weeks), 1fr); color: var(--muted-foreground); font-size: var(--text-micro); }
.month-labels span { white-space: nowrap; }
.weekday-labels { display: grid; grid-template-rows: repeat(7, var(--cell)); gap: var(--gap); font-size: var(--text-micro); color: var(--muted-foreground); align-items: center; }
.contribution-grid { display: grid; grid-auto-flow: column; grid-template-rows: repeat(7, var(--cell)); grid-template-columns: repeat(var(--weeks), minmax(0, 1fr)); gap: var(--gap); }
.contribution-cell { display: block; height: var(--cell, 10px); min-width: 0; border: 1px solid transparent; border-radius: 2px; padding: 0; background: color-mix(in srgb, var(--muted-foreground) 15%, var(--surface)); }
button.contribution-cell:hover, button.contribution-cell:focus-visible, button.contribution-cell[aria-pressed="true"] { outline: 1px solid var(--foreground); outline-offset: 1px; }
.level--1 { background: transparent; border-color: color-mix(in srgb, var(--border) 65%, transparent); }
.level-1 { background: color-mix(in srgb, var(--primary) 25%, var(--surface)); }
.level-2 { background: color-mix(in srgb, var(--primary) 45%, var(--surface)); }
.level-3 { background: color-mix(in srgb, var(--primary) 70%, var(--surface)); }
.level-4 { background: var(--primary); }
.year-rail { display: flex; flex-direction: column; gap: 4px; }
.year-rail button { padding: 4px 8px; border-radius: var(--radius-sm); font-size: var(--text-caption); color: var(--muted-foreground); }
.year-rail button[aria-pressed="true"] { background: var(--primary); color: var(--primary-foreground); }
.calendar-foot { display: flex; flex-wrap: wrap; justify-content: space-between; gap: 8px; font-size: var(--text-micro); color: var(--muted-foreground); }
.intensity-legend { display: flex; align-items: center; gap: 3px; }
.intensity-legend i { width: 10px; }
.selected-day { margin: 0; padding: 8px; border: 1px dashed var(--border); border-radius: var(--radius-sm); font-size: var(--text-caption); }
.coverage-note { margin: 0; font-size: var(--text-micro); color: var(--subtle-foreground); }
.calendar-tooltip { position: fixed; pointer-events: none; z-index: 1100; max-width: 280px; }
</style>
