<script setup lang="ts">
import { computed, shallowRef, watch } from "vue";
import { useI18n } from "vue-i18n";
import FButton from "@/components/ui/FButton.vue";
import LocalFilePicker from "@/pages/runtime-observer/LocalFilePicker.vue";
import RuleEligibility from "@/pages/runtime-observer/RuleEligibility.vue";
import ResourceEffects from "@/pages/runtime-observer/ResourceEffects.vue";
import { bridgeResult, bridgeEventFields } from "./bridgePresentation";
import type { Raw } from "@/pages/runtime-observer/diagnostics";
import {
  analyzeMechanisms,
  finite,
  hexId,
  importMechanismLog,
  instanceTick,
  laterRuleEntry,
  record,
  type Story,
} from "./mechanismAnalysis";
import HourlyCharts from "./HourlyCharts.vue";
import ruleIndex from "./hv-rule-index.json";

const catalog: Record<
  string,
  { name: string; file: string; line: number; edges: string[][] }
> = ruleIndex;
const idsByName = new Map(
  Object.entries(catalog).map(([id, rule]) => [rule.name.toLowerCase(), id]),
);
const props = defineProps<{ rows: Raw[] }>();
const { t, te } = useI18n();
const snapshot = shallowRef<Raw[] | null>(null);
const filename = shallowRef("");
const error = shallowRef("");
const selection = shallowRef("");
const page = shallowRef(0);
const search = shallowRef("");
const stepPage = shallowRef(0);
let request = 0;
const analysis = computed(() =>
  analyzeMechanisms(snapshot.value ?? props.rows),
);
const filtered = computed(() => {
  const q = search.value.trim().toLowerCase();
  return q
    ? analysis.value.stories.filter((s) =>
        [subject(s), s.unit, s.subject, t("mechanisms." + s.stage)]
          .join(" ")
          .toLowerCase()
          .includes(q),
      )
    : analysis.value.stories;
});
const pages = computed(() => Math.max(1, Math.ceil(filtered.value.length / 8)));
const visible = computed(() =>
  filtered.value.slice(page.value * 8, page.value * 8 + 8),
);
const selected = computed(
  () =>
    filtered.value.find((s) => s.key === selection.value) ?? visible.value[0],
);
watch(search, () => {
  page.value = 0;
  selection.value = "";
});
const stepPages = computed(() =>
  Math.max(1, Math.ceil((selected.value?.steps.length ?? 0) / 12)),
);
const steps = computed(
  () =>
    selected.value?.steps.slice(
      stepPage.value * 12,
      stepPage.value * 12 + 12,
    ) ?? [],
);
watch(pages, (n) => {
  page.value = Math.min(page.value, n - 1);
});
watch(
  () => selected.value?.key,
  () => {
    stepPage.value = 0;
  },
);
watch(stepPages, (n) => {
  stepPage.value = Math.min(stepPage.value, n - 1);
});
function changePage(delta: number) {
  page.value += delta;
  selection.value = "";
}
function mode(live: boolean) {
  request++;
  filename.value = "";
  error.value = "";
  snapshot.value = live ? null : [...props.rows];
  page.value = 0;
  selection.value = "";
}
async function load(file: File) {
  const id = ++request;
  error.value = "";
  if (file.size > 32 * 1024 * 1024) {
    error.value = "size";
    return;
  }
  try {
    const rows = await importMechanismLog(await file.text(), file.name);
    if (id !== request) return;
    snapshot.value = rows;
    filename.value = file.name;
    page.value = 0;
    selection.value = "";
    stepPage.value = 0;
  } catch {
    if (id === request) error.value = "invalid";
  }
}
function subject(s: Story) {
  if (s.stage === "inventory" && te("assetCapture.resource." + s.subject))
    return t("assetCapture.resource." + s.subject);
  return catalog[s.subject]?.name ?? s.subject;
}
function reading(v: unknown) {
  if (v == null) return t("mechanisms.noReading");
  const bin = record(v);
  if (finite(bin.amount))
    return finite(bin.capacity)
      ? `${bin.amount} / ${bin.capacity}`
      : String(bin.amount);
  if (finite(bin.actual)) return `${bin.actual}%`;
  return "—";
}
function inventory(row: Raw) {
  const before = record(row.before),
    after = record(row.after);
  if (row.before == null)
    return t("mechanisms.first", { value: reading(row.after) });
  if (row.after == null)
    return t("mechanisms.lost", { value: reading(row.before) });
  const key =
    finite(after.amount) && finite(before.amount)
      ? after.amount > before.amount
        ? "increase"
        : after.amount < before.amount
          ? "decrease"
          : "updated"
      : "updated";
  return t("mechanisms." + key, {
    before: reading(before),
    after: reading(after),
  });
}
function transaction(row: Raw) {
  const role = t(
    row.role === "creator" ? "assetCapture.creator" : "assetCapture.sourceUnit",
  );
  const stage = ["observed", "changed", "unobserved"].includes(
    String(row.phase),
  )
    ? String(row.phase)
    : "observed";
  const cargo = Array.isArray(row.cargo)
    ? row.cargo
        .map((x) => record(x))
        .map((x) => `${x.name ?? x.resourceId} × ${x.amount}`)
        .join(", ")
    : "";
  const id = hexId(row.transportRuleId);
  const rule = id ? (catalog[id]?.name ?? id) : undefined;
  return (
    t("assetCapture.transactionPhase." + stage) +
    " · " +
    role +
    (cargo ? t("assetCapture.transactionCargo", { cargo }) : "") +
    (rule ? t("mechanisms.transportRule", { rule }) : "")
  );
}
function bridgeSummary(row: Raw) {
  if (row.channel === "event") {
    const values = bridgeEventFields(row)
      .map(([k, v]) => `${k}=${v}`)
      .join(" · ");
    return t("mechanisms.bridgeEvent", { id: row.eventID ?? "—", values });
  }
  if (row.channel === "invoke") return t("mechanisms.bridgeRequest");
  return t("mechanisms.bridgeResult", {
    value: bridgeResult(row) ?? t("mechanisms.unknown"),
  });
}
function nearby(row: Raw) {
  return (analysis.value.transactions.get(instanceTick(row) ?? "") ?? [])
    .slice(0, 3)
    .map((tx) => {
      const cargo = Array.isArray(tx.cargo)
        ? tx.cargo
            .map((x) => record(x))
            .map((x) => `${x.name ?? x.resourceId} × ${x.amount}`)
            .join(", ")
        : "";
      return t("mechanisms.nearby", {
        tx: `${tx.transactionSlot}/${tx.transactionStamp}`,
        cargo: cargo || t("mechanisms.unknown"),
      });
    });
}
function when(row: Raw, i: number) {
  const parts = [`#${finite(row.sequence) ? row.sequence : i + 1}`];
  if (finite(row.simTicks)) parts.push(`tick ${row.simTicks}`);
  if (
    finite(row.gameClockSeconds) &&
    row.gameClockSeconds >= 0 &&
    row.gameClockSeconds < 86400
  )
    parts.push(
      new Date(Math.floor(row.gameClockSeconds) * 1000)
        .toISOString()
        .slice(11, 19),
    );
  return parts.join(" · ");
}
const reference = computed(() =>
  selected.value &&
  ["execution", "condition", "effect"].includes(selected.value.stage)
    ? catalog[selected.value.subject]
    : undefined,
);
const successors = computed(() =>
  (reference.value?.edges ?? []).map(([branch, name]) => {
    const id = idsByName.get(name.toLowerCase());
    const later =
      id && selected.value
        ? laterRuleEntry(analysis.value.stories, selected.value, id)
        : undefined;
    return { branch, name, later };
  }),
);
</script>
<template>
  <HourlyCharts :stories="analysis.stories" />
  <section class="analysis" :aria-label="t('mechanisms.title')">
    <header>
      <h3>{{ t("mechanisms.title") }}</h3>
      <span>{{
        filename ||
        t(snapshot === null ? "mechanisms.live" : "mechanisms.paused")
      }}</span>
      <FButton variant="secondary" @click="mode(snapshot !== null)">{{
        t(snapshot === null ? "mechanisms.freeze" : "mechanisms.resume")
      }}</FButton>
      <LocalFilePicker
        :label="t('mechanisms.import')"
        accept=".json,.jsonl,.ndjson"
        @select="load"
      />
    </header>
    <p v-if="error" role="alert">{{ t("mechanisms." + error) }}</p>
    <input
      v-if="analysis.stories.length"
      type="search"
      v-model="search"
      :aria-label="t('mechanisms.search')"
      :placeholder="t('mechanisms.search')"
    />
    <p v-if="!selected">
      {{
        t(
          analysis.stories.length
            ? "assetCapture.noMatches"
            : analysis.ignored
              ? "mechanisms.bridgeOnly"
              : "mechanisms.empty",
        )
      }}
    </p>
    <template v-else>
      <p>
        {{
          t("mechanisms.coverage", {
            groups: analysis.stories.length,
            ignored: analysis.ignored,
          })
        }}
      </p>
      <div class="columns">
        <nav><small>{{ t("mechanisms.subjects") }}</small>
          <div class="choices" role="group" :aria-label="t('mechanisms.subjects')">
          <button
            v-for="s in visible"
            :key="s.key"
            :aria-pressed="s.key === selected.key"
            @click="selection = s.key"
          >
            <strong>{{ subject(s) }}</strong
            ><small
              >{{ t("mechanisms." + s.stage) }} · {{ s.unit ?? "—" }} ·
              {{ s.steps.length }}</small
            >
          </button>
          <div v-if="pages > 1" class="pager">
            <FButton
              variant="secondary"
              :disabled="!page"
              @click="changePage(-1)"
              >‹</FButton
            >{{ page + 1 }} / {{ pages
            }}<FButton
              variant="secondary"
              :disabled="page + 1 >= pages"
              @click="changePage(1)"
              >›</FButton
            >
          </div>
          </div>
        </nav>
        <article>
          <h4>
            {{ subject(selected) }}
            <small v-if="selected.unit">{{
              t("mechanisms.instance", { unit: selected.unit })
            }}</small>
          </h4>
          <p v-if="reference">
            {{
              t("mechanisms.source", {
                file: reference.file,
                line: reference.line,
              })
            }}
          </p>
          <p v-for="edge in successors" :key="edge.branch + edge.name">
            {{ edge.branch }} → {{ edge.name }} ·
            {{
              edge.later
                ? t("mechanisms.targetSeen", {
                    at: when(edge.later.row, edge.later.index),
                  })
                : t("mechanisms.targetUnseen")
            }}
          </p>
          <p v-if="selected.stage === 'inventory'">
            {{ t("mechanisms.sampleHint") }}
          </p>
          <p v-if="selected.stage === 'transaction'">
            {{ t("mechanisms.txHint") }}
          </p>
          <p
            v-if="['condition', 'execution', 'effect'].includes(selected.stage)"
          >
            {{ t("mechanisms.correlation") }}
          </p>
          <ol>
            <li v-for="step in steps" :key="step.index">
              <small
                >{{ when(step.row, step.index) }} ·
                {{ t("mechanisms." + step.stage) }}</small
              >
              <template v-if="step.stage === 'inventory'"
                ><p>{{ inventory(step.row) }}</p>
                <p v-if="record(step.row.after).amount === 0">
                  {{ t("mechanisms.depleted") }}
                </p>
                <p
                  v-else-if="
                    finite(record(step.row.after).amount) &&
                    record(step.row.after).amount ===
                      record(step.row.after).capacity
                  "
                >
                  {{ t("mechanisms.full") }}
                </p>
                <p v-for="(info, i) in nearby(step.row)" :key="i">{{ info }}</p>
                <small v-if="record(step.row.staticRuleExample).rule"
                  >{{ t("assetCapture.staticExample") }} ·
                  {{ record(step.row.staticRuleExample).rule }} ·
                  {{ record(step.row.staticRuleExample).file }}:{{
                    record(step.row.staticRuleExample).line
                  }}</small
                ></template
              >
              <p v-else-if="step.stage === 'transaction'">
                {{ transaction(step.row) }}
              </p>
              <p v-else-if="step.stage === 'bridge'">
                {{ bridgeSummary(step.row) }}
              </p>
              <template v-else-if="step.stage === 'condition'"
                ><p v-if="typeof step.row.nativeAllowed === 'boolean'">
                  {{
                    t(
                      step.row.nativeAllowed
                        ? "mechanisms.allowed"
                        : "mechanisms.blocked",
                    )
                  }}
                </p>
                <RuleEligibility :evidence="step.row" query=""
              /></template>
              <ResourceEffects
                v-else-if="step.stage === 'effect'"
                :operations="step.row.operations"
                query=""
              />
              <p v-else>
                {{
                  t("mechanisms.ruleEntry", {
                    count: step.row.applyCount ?? "—",
                  })
                }}
              </p>
            </li>
          </ol>
          <div v-if="stepPages > 1" class="pager">
            <FButton
              variant="secondary"
              :disabled="!stepPage"
              @click="stepPage--"
              >‹</FButton
            >{{ stepPage + 1 }} / {{ stepPages
            }}<FButton
              variant="secondary"
              :disabled="stepPage + 1 >= stepPages"
              @click="stepPage++"
              >›</FButton
            >
          </div>
        </article>
      </div>
    </template>
  </section>
</template>
<style scoped>
.analysis {
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  background: var(--surface);
  padding: 1rem;
  min-width: 0;
}
header,
.pager {
  display: flex;
  align-items: center;
  gap: 0.7rem;
  flex-wrap: wrap;
}
h3,
h4,
p {
  margin: 0 0 0.45rem;
}
header {
  margin-bottom: 0.75rem;
}
header h3 {
  margin: 0;
  margin-right: auto;
}
.columns {
  display: grid;
  grid-template-columns: minmax(12rem, 1fr) minmax(0, 3fr);
  gap: 1rem;
}
nav {
  display: grid;
  align-content: start;
  gap: 0.25rem;
}
nav > button {
  text-align: start;
  padding: 0.4rem 0.6rem;
  color: inherit;
  border: 1px solid transparent;
  border-radius: var(--radius-sm);
  background: transparent;
  overflow-wrap: anywhere;
}
nav > button[aria-pressed="true"] {
  border-color: var(--border);
  background: var(--accent);
}
nav small {
  display: block;
}
small,
header span {
  color: var(--muted-foreground);
}
article {
  min-width: 0;
  overflow-wrap: anywhere;
}
ol {
  padding-left: 1.5rem;
}
li {
  padding: 0.35rem 0;
}
.pager {
  margin-top: 0.5rem;
}
@media (max-width: 740px) {
  .columns {
    grid-template-columns: 1fr;
  }
}

.choices > button:not(:disabled) { cursor:pointer; transition:background-color .15s, transform .12s, border-color .15s }
.choices > button:not(:disabled):hover { background:var(--surface-elevated); border-color:var(--ring) }
.choices > button:not(:disabled):active { transform:scale(.96) }
.choices > button[aria-pressed="true"] { outline:1px solid var(--primary); outline-offset:-1px; background:color-mix(in srgb,var(--primary) 15%,var(--surface)) }
.choices > button:focus-visible { outline:2px solid var(--ring); outline-offset:1px }
@media(prefers-reduced-motion:reduce){ .choices > button:not(:disabled){transition:none} .choices > button:not(:disabled):active{transform:none} }

.analysis { height:34rem; box-sizing:border-box; display:flex; flex-direction:column; gap: .35rem; overflow:auto }
.analysis input { align-self:flex-start; border:1px solid var(--border); background:var(--surface-elevated); padding: .4rem .75rem; border-radius:var(--radius-sm); color:inherit }
.columns { flex:1; min-height:0 }
.columns nav,.columns article { overflow:auto; padding: 3px; scrollbar-width:none }
.analysis {scrollbar-width:none}
.choices {display:grid; gap: 5px}
.choices > button {text-align:start; color:inherit; padding: .5rem .7rem; border:1px solid var(--border);border-radius:var(--radius-sm); background:transparent}
article ol {list-style:none; padding: 0;display:grid;gap: .65rem}
article li {padding: .8rem 1rem;border:1px solid var(--border);border-radius:var(--radius-sm);background:var(--surface-elevated)}
article li > small:first-child {display:block;margin-bottom:.4rem;font-variant-numeric:tabular-nums}
@media(max-width:740px){.columns{grid-template-rows:minmax(6rem,1fr) minmax(9rem,2fr)}}
</style>
