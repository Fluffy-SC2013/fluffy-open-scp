<script setup lang="ts">
import { computed } from "vue";
import { useI18n } from "vue-i18n";
import FStatValue from "@/components/ui/FStatValue.vue";
import ProjectActivityCalendar from "./ProjectActivityCalendar.vue";
import type { ModProjectStats } from "@/api/tauri";

/** Project metrics use the shared IDE typography and actual project data. */
const props = defineProps<{ stats: ModProjectStats | null }>();
const { t } = useI18n();



function formatBytes(bytes: number): string {
  if (bytes >= 1024 ** 3) return `${(bytes / 1024 ** 3).toFixed(1)} GB`;
  if (bytes >= 1024 ** 2) return `${(bytes / 1024 ** 2).toFixed(1)} MB`;
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(0)} KB`;
  return `${bytes} B`;
}

const kpis = computed(() => [
  {
    label: t("studio.dashboard.kpiTotal"),
    value: String(props.stats?.total ?? 0),
  },
  {
    label: t("studio.dashboard.kpiGroups"),
    value: String(
      props.stats?.groupCounts.filter((entry) => entry.count > 0).length ?? 0,
    ),
  },
  {
    label: t("studio.dashboard.kpiDisk"),
    value: formatBytes(props.stats?.diskBytes ?? 0),
  },
]);

const hasData = computed(() => (props.stats?.total ?? 0) > 0);

/** 分组分布：横排 tick rows，长度∝数量，峰值主角用主色。 */
const groupRows = computed(() => {
  const entries = [...(props.stats?.groupCounts ?? [])].sort(
    (a, b) => b.count - a.count,
  );
  const max = Math.max(1, ...entries.map((entry) => entry.count));
  return entries.map((entry) => ({
    label:
      entry.groupId === null || entry.groupId === undefined
        ? t("studio.dashboard.ungrouped")
        : (entry.name ?? t("studio.dashboard.ungrouped")),
    count: entry.count,
    ratio: entry.count / max,
    hero: entry.count === max,
  }));
});

function statusLabel(status: string): string {
  const key = `studio.dashboard.status.${status}`;
  const label = t(key);
  return label === key ? status : label;
}
</script>

<template>
  <section class="dashboard" :aria-label="$t('studio.dashboard.title')">
    <div class="kpi-row">
      <div v-for="kpi in kpis" :key="kpi.label" class="kpi-card">
        <span class="kpi-value"><FStatValue :value="kpi.value" /></span>
        <span class="kpi-label">{{ kpi.label }}</span>
      </div>
    </div>
    <div v-if="hasData" class="chart-grid">
      <!-- 分组分布：tick rows -->
      <article class="chart-card">
        <h2>{{ $t("studio.dashboard.groupDistTitle") }}</h2>
        <div class="rungs" role="img" :aria-label="$t('studio.dashboard.groupDistSub')">
          <div v-for="row in groupRows" :key="row.label" class="rung">
            <span class="rung-label" :title="row.label">{{ row.label }}</span>
            <span class="rung-track">
              <span
                class="rung-bar"
                :class="{ hero: row.hero }"
                :style="{ width: `${row.ratio * 100}%` }"
              ></span>
            </span>
            <span class="rung-value">{{ row.count }}</span>
          </div>
        </div>
        <p class="source">{{ $t("studio.dashboard.source") }}</p>
      </article>

      <!-- 开发热力 = 近 30 天活动 + 项目状态构成 -->
      <article class="chart-card heat-card">
        <h2>{{ $t("studio.dashboard.contributionsTitle") }}</h2>
        <ProjectActivityCalendar :days="stats?.recentActivity ?? []" />

        <div class="heat-foot">
          <p class="status-legend">
            <span
              v-for="entry in stats?.statusCounts ?? []"
              :key="entry.status"
              class="status-item"
            >
              <b>{{ entry.count }}</b> {{ statusLabel(entry.status) }}
            </span>
          </p>

        </div>
        <p class="source">{{ $t("studio.dashboard.source") }}</p>
      </article>
    </div>
    <p v-else class="dashboard-empty">{{ $t("studio.dashboard.empty") }}</p>
  </section>
</template>

<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.dashboard {
  display: grid;
  gap: var(--space-lg);
}
.kpi-row {
  display: grid;
  gap: var(--space-lg);
  grid-template-columns: repeat(3, minmax(0, 1fr));
}
.kpi-card {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-lg);
  box-shadow: var(--shadow-sm);
  display: flex;
  align-items: baseline;
  gap: var(--space-md);
  padding: var(--space-md) var(--space-lg);
}
.kpi-value {
  font-size: var(--text-title);
  font-variant-numeric: tabular-nums;
  font-weight: 600;
  letter-spacing: -0.02em;
}
.kpi-label {
  color: var(--muted-foreground);
  font-size: var(--text-caption);
  letter-spacing: normal;
  text-transform: none;
}
.chart-grid {
  display: grid;
  gap: var(--space-lg);
  grid-template-columns: minmax(0, 1fr) minmax(0, 2fr);
}
.chart-card {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-lg);
  box-shadow: var(--shadow-sm);
  display: flex;
  flex-direction: column;
  min-width: 0;
  gap: var(--space-sm);
  padding: var(--space-md) var(--space-lg) var(--space-lg);
}
.chart-card h2 {
  font-size: var(--text-body);
  letter-spacing: -0.01em;
  margin: 0;
}
.sub {
  color: var(--muted-foreground);
  align-items: center;
  display: flex;
  font-size: var(--text-caption);
  gap: var(--space-sm);
  margin: 0;
}
.source {
  color: var(--subtle-foreground);
  font-size: var(--text-micro);
  letter-spacing: normal;
  margin: auto 0 0;
  padding-top: var(--space-md);
  text-transform: none;
}
/* 分组分布：tick rows */
.rungs {
  display: grid;
  gap: var(--space-md);
  padding: var(--space-md) 0 var(--space-lg);
}
.rung {
  align-items: center;
  display: grid;
  gap: var(--space-md);
  grid-template-columns: minmax(72px, 120px) minmax(0, 1fr) 24px;
}
.rung-label {
  color: var(--muted-foreground);
  font-size: var(--text-caption);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.rung-track {
  background: color-mix(in srgb, var(--muted-foreground) 10%, transparent);
  border-radius: 999px;
  height: 14px;
  overflow: hidden;
}
.rung-bar {
  background: var(--muted-foreground);
  border-radius: 999px;
  display: block;
  height: 100%;
  transition: width 300ms ease;
}
.rung-bar.hero {
  background: var(--primary);
}
.rung-value {
  color: var(--muted-foreground);
  font-size: var(--text-caption);
  font-variant-numeric: tabular-nums;
  text-align: end;
}
/* GitHub contributions 热力 */
.heat-card {
  gap: var(--space-md);
}
.heat-head {
  align-items: baseline;
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-md) var(--space-lg);
  justify-content: space-between;
}
.heat-count {
  color: var(--muted-foreground);
  font-size: var(--text-caption);
  font-variant-numeric: tabular-nums;
  margin: 0;
}
.heat-foot {
  align-items: center;
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-md) var(--space-xl);
  justify-content: space-between;
  padding-top: var(--space-2xs);
}
.status-legend {
  color: var(--muted-foreground);
  display: flex;
  flex-wrap: wrap;
  font-size: var(--text-caption);
  gap: var(--space-lg);
  margin: 0;
}
.status-item b {
  color: var(--foreground);
  font-variant-numeric: tabular-nums;
}
.heat-scale {
  align-items: center;
  color: var(--subtle-foreground);
  display: flex;
  font-size: var(--text-micro);
  gap: 3px;
  margin: 0;
}
.heat-scale .heat-cell {
  flex: none;
}
.dashboard-empty {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-lg);
  color: var(--muted-foreground);
  font-size: var(--text-caption);
  padding: 26px var(--space-lg);
  text-align: center;
}
@media (max-width: 980px) {
  .chart-grid {
    grid-template-columns: 1fr;
  }
}
</style>
