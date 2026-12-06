<script setup lang="ts">
import { computed } from "vue";
import { useI18n } from "vue-i18n";
import { finite, type Story, type Stage } from "./mechanismAnalysis";

const props = defineProps<{ stories: Story[] }>();
const { t } = useI18n();
const colors: Record<Stage, string> = {
  inventory: "#48aaff",
  transaction: "#f9ac58",
  execution: "#55c997",
  condition: "#c48bf4",
  effect: "#ff758d",
  bridge: "#51cdd0",
};
const metrics = ["hourCount", "interval"] as const;
type Bucket = { count: number; gaps: number; seconds: number };
const charts = computed(() => {
  const steps = props.stories
    .flatMap((s) => s.steps)
    .sort((a, b) => a.index - b.index);
  const buckets = new Map<number, Map<Stage, Bucket>>();
  const previous = new Map<Stage, number>();
  let day = 0,
    lastClock = 0;
  for (const { row, stage } of steps) {
    const clock = row.gameClockSeconds;
    if (!finite(clock) || clock < 0 || clock >= 86400) continue;
    if (lastClock - clock > 43200) day++;
    lastClock = clock;
    const time = day * 86400 + clock,
      hour = Math.floor(time / 3600);
    const bin = buckets.get(hour) ?? new Map<Stage, Bucket>();
    const value = bin.get(stage) ?? { count: 0, gaps: 0, seconds: 0 };
    value.count++;
    const prev = previous.get(stage);
    if (prev !== undefined && time >= prev) {
      value.gaps++;
      value.seconds += time - prev;
    }
    previous.set(stage, time);
    bin.set(stage, value);
    buckets.set(hour, bin);
  }
  const hours = [...buckets.keys()].sort((a, b) => a - b);
  const start = hours[0] ?? 0,
    end = hours.at(-1) ?? 0;
  return metrics.map((key) => {
    const series = (Object.keys(colors) as Stage[])
      .map((stage) => {
        const points = hours.flatMap((hour) => {
          const b = buckets.get(hour)?.get(stage);
          if (key === "interval" && !b?.gaps) return [];
          return [
            {
              hour,
              value:
                key === "hourCount"
                  ? (b?.count ?? 0)
                  : b!.seconds / b!.gaps / 60,
            },
          ];
        });
        return { stage, points };
      })
      .filter((s) => previous.has(s.stage) && s.points.length);
    const max = Math.max(
      1,
      ...series.flatMap((s) => s.points.map((p) => p.value)),
    );
    return {
      key,
      start,
      end,
      max,
      series: series.map((s) => {
        const points = s.points.map((p) => ({
          ...p,
          x:
            end === start ? 250 : 25 + (450 * (p.hour - start)) / (end - start),
          y: 93 - (82 * p.value) / max,
        }));
        const path = points
          .map(
            (p, i) =>
              (i && p.hour === points[i - 1].hour + 1 ? "L" : "M") +
              p.x +
              " " +
              p.y,
          )
          .join(" ");
        return { ...s, points, path };
      }),
    };
  });
});
function label(hour: number) {
  return (
    "D" +
    (Math.floor(hour / 24) + 1) +
    " · " +
    String(hour % 24).padStart(2, "0") +
    ":00"
  );
}
</script>
<template>
  <div class="charts">
    <section v-for="c in charts" :key="c.key">
      <h4>{{ t("mechanisms." + c.key) }}</h4>
      <div v-if="c.series.length" class="legend">
        <span v-for="s in c.series" :key="s.stage"
          ><i :style="{ background: colors[s.stage] }" />{{
            t("mechanisms." + s.stage)
          }}</span
        >
      </div>
      <div v-if="!c.series.length" class="empty">
        {{
          t(c.key === "interval" ? "mechanisms.noPair" : "mechanisms.noTime")
        }}
      </div>
      <template v-else>
        <svg
          viewBox="0 0 500 105"
          role="img"
          :aria-label="t('mechanisms.' + c.key)"
        >
          <path
            d="M25 11H475 M25 52H475 M25 93H475"
            stroke="var(--border)"
            fill="none"
          />
          <text x="1" y="12">{{ Number(c.max.toPrecision(3)) }}</text>
          <text x="1" y="94">0</text>
          <g v-for="s in c.series" :key="s.stage">
            <path
              :d="s.path"
              fill="none"
              :stroke="colors[s.stage]"
              stroke-width="2"
            />
            <circle
              v-for="p in s.points"
              :key="p.hour"
              :cx="p.x"
              :cy="p.y"
              r="2.4"
              :fill="colors[s.stage]"
            >
              <title>
                {{ label(p.hour) }} · {{ t("mechanisms." + s.stage) }} ·
                {{ Number(p.value.toFixed(2)) }}
              </title>
            </circle>
          </g>
        </svg>
        <footer>
          <span>{{ label(c.start) }}</span
          >{{ t("mechanisms.hourAxis") }}<span>{{ label(c.end) }}</span>
        </footer>
      </template>
    </section>
  </div>
</template>
<style scoped>
.charts {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 22rem), 1fr));
  gap: 0.8rem;
  margin: 0.8rem 0;
}
section {
  border: 1px solid var(--border);
  background: var(--surface);
  padding: 0.9rem 1rem;
  border-radius: var(--radius-sm);
  min-width: 0;
}
h4 {
  margin: 0 0 0.6rem;
}
.legend,
footer {
  display: flex;
  gap: 0.7rem;
  flex-wrap: wrap;
  color: var(--muted-foreground);
  font-size: var(--text-caption);
}
.legend span {
  display: inline-flex;
  align-items: center;
  gap: 0.3rem;
}
i {
  width: 0.55rem;
  height: 0.55rem;
  border-radius: 50%;
}
svg {
  width: 100%;
  height: 7rem;
}
text {
  fill: var(--muted-foreground);
  font-size: var(--text-micro);
}
footer {
  justify-content: space-between;
}
.empty {
  display: grid;
  place-items: center;
  height: 7rem;
  color: var(--muted-foreground);
}
</style>
