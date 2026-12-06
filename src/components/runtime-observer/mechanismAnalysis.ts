import {
  analyze,
  parseTrace,
  type Raw,
} from "@/pages/runtime-observer/diagnostics";
import { bridgeRequest } from "./bridgePresentation";

export type Stage =
  "condition" | "execution" | "effect" | "transaction" | "inventory" | "bridge";
export interface Step {
  row: Raw;
  stage: Stage;
  index: number;
}
export interface Story {
  key: string;
  stage: Stage;
  subject: string;
  unit?: string;
  steps: Step[];
  last: number;
}
export const record = (v: unknown): Raw =>
  v && typeof v === "object" && !Array.isArray(v) ? (v as Raw) : {};
export const finite = (v: unknown): v is number =>
  typeof v === "number" && Number.isFinite(v);
export function hexId(value: unknown) {
  const n =
    typeof value === "string" && /^0x[0-9a-f]{1,8}$/i.test(value)
      ? Number(value)
      : value;
  return finite(n) && Number.isInteger(n) && n >= 0 && n <= 0xffffffff
    ? "0x" + n.toString(16).toUpperCase().padStart(8, "0")
    : undefined;
}
const channels = new Map<string, Stage>([
  ["simulation.condition", "condition"],
  ["simulation.rule", "execution"],
  ["simulation.effect", "effect"],
  ["asset.transaction", "transaction"],
  ["asset.resource", "inventory"],
]);
const phaseOrder: Record<Stage, number> = {
  condition: 0,
  execution: 1,
  effect: 2,
  transaction: 3,
  inventory: 4,
  bridge: 5,
};

/** A story groups comparable observations. A tick is not an invocation identifier. */
export function analyzeMechanisms(rows: Raw[]) {
  const groups = new Map<string, Story>();
  const transactions = new Map<string, Raw[]>();
  const bridgeRows = rows.filter(
    (r) =>
      ["invoke", "result", "event"].includes(String(r.channel)) &&
      !["gamespeed", "totalElapsedGameTime", "periodTimes"].includes(
        String(bridgeRequest(r)).split("/")[0],
      ) &&
      r.eventID !== 182429322,
  );
  const pairs = new Map(
    analyze(bridgeRows, "bridge").rows.map((e) => [e.raw, e]),
  );
  let ignored = 0;
  rows.forEach((row, index) => {
    const bridge = pairs.get(row);
    const stage = bridge ? "bridge" : channels.get(String(row.channel));
    if (!stage) {
      ignored++;
      return;
    }
    const unit =
      finite(row.unitSlot) && finite(row.unitStamp)
        ? `${row.unitSlot}/${row.unitStamp}`
        : undefined;
    const mapping = record(row.mapping);
    const rule = hexId(row.ruleId ?? mapping.ruleIdHex ?? mapping.ruleId);
    const global =
      row.scope === "global" || String(row.phase).startsWith("global-");
    const owner = unit ?? (global ? "global" : null);
    let identity: unknown[];
    let subject: string;
    if (stage === "bridge" && bridge) {
      const peer = bridge.pair;
      identity = [
        "bridge",
        peer === undefined ? bridge.id : Math.min(bridge.id, peer),
      ];
      subject = String(bridgeRequest(row) || row.name || row.eventID || "—");
    } else if (stage === "inventory") {
      subject = String(row.name ?? hexId(row.resourceId) ?? "—");
      identity = [
        stage,
        row.buildingEntryId,
        row.unitEntryId,
        unit ?? index,
        row.resourceId ?? subject,
      ];
    } else if (stage === "transaction") {
      const key = instanceTick(row);
      if (key && row.phase !== "unobserved") {
        const at = transactions.get(key) ?? [];
        at.push(row);
        transactions.set(key, at);
      }
      subject =
        finite(row.transactionSlot) && finite(row.transactionStamp)
          ? `${row.transactionSlot}/${row.transactionStamp}`
          : "—";
      identity = [
        stage,
        row.buildingEntryId,
        unit ?? index,
        subject === "—" ? index : subject,
        row.role,
      ];
    } else {
      subject =
        rule ??
        (finite(row.ruleIndex ?? mapping.ruleIndex)
          ? `#${row.ruleIndex ?? mapping.ruleIndex}`
          : "—");
      identity = [
        "rule",
        owner ?? index,
        rule ?? index,
        row.ruleIndex ?? mapping.ruleIndex,
        row.threadId,
        finite(row.simTicks) ? row.simTicks : `row-${index}`,
      ];
    }
    const key = JSON.stringify([row.game, ...identity]);
    const story = groups.get(key) ?? {
      key,
      stage,
      subject,
      unit,
      steps: [],
      last: index,
    };
    story.steps.push({ row, stage, index });
    story.last = index;
    groups.set(key, story);
  });
  for (const story of groups.values()) {
    story.steps.sort((a, b) => {
      if (finite(a.row.simTicks) && finite(b.row.simTicks)) {
        return (
          a.row.simTicks - b.row.simTicks ||
          phaseOrder[a.stage] - phaseOrder[b.stage] ||
          a.index - b.index
        );
      }
      return a.index - b.index;
    });
    story.stage = story.steps[0].stage;
  }
  const stories = [...groups.values()];
  const allTimed = stories.every((s) => finite(s.steps.at(-1)?.row.simTicks));
  stories.sort(
    (a, b) =>
      (allTimed
        ? Number(b.steps.at(-1)?.row.simTicks) -
          Number(a.steps.at(-1)?.row.simTicks)
        : 0) || b.last - a.last,
  );
  return { stories, ignored, transactions };
}

/** A later probe entry corroborates presence of the target, not which caller selected it. */
export function laterRuleEntry(stories: Story[], from: Story, target: string) {
  const row = from.steps[0].row;
  if (
    !finite(row.simTicks) ||
    (!from.unit &&
      row.scope !== "global" &&
      !String(row.phase).startsWith("global-"))
  )
    return;
  let earliest: Step | undefined;
  for (const story of stories) {
    if (story.subject !== target || story.unit !== from.unit) continue;
    for (const step of story.steps) {
      const r = step.row;
      if (
        step.stage !== "execution" ||
        r.game !== row.game ||
        !finite(r.simTicks) ||
        r.simTicks < row.simTicks ||
        (!from.unit && r.scope !== "global") ||
        (r.simTicks === row.simTicks && step.index <= from.last)
      )
        continue;
      if (!earliest || r.simTicks < Number(earliest.row.simTicks))
        earliest = step;
    }
  }
  return earliest;
}

export function instanceTick(row: Raw) {
  if (
    ![row.unitSlot, row.unitStamp, row.simTicks, row.buildingEntryId].every(
      finite,
    )
  )
    return;
  return JSON.stringify([
    row.game,
    row.buildingEntryId,
    row.unitSlot,
    row.unitStamp,
    row.simTicks,
  ]);
}

export async function importMechanismLog(
  text: string,
  name: string,
): Promise<Raw[]> {
  const source = text.replace(/^\uFEFF/, "").trim();
  if (source.startsWith("[")) {
    const rows: unknown = JSON.parse(source);
    if (
      !Array.isArray(rows) ||
      rows.some((row) => !row || typeof row !== "object" || Array.isArray(row))
    )
      throw new Error("format");
    return rows;
  }
  const session = await parseTrace(source, name);
  if (session.invalid.length) throw new Error("format");
  return session.rows.map((row) => row.raw);
}
