import { flushPromises, mount } from "@vue/test-utils";
import { describe, expect, it } from "vitest";
import { i18n } from "@/locales";
import LocalFilePicker from "@/pages/runtime-observer/LocalFilePicker.vue";
import conditions from "@/pages/runtime-observer/fixtures/rule-conditions.json";
import {
  analyzeMechanisms,
  importMechanismLog,
  laterRuleEntry,
} from "./mechanismAnalysis";
import Card from "./MechanismAnalysis.vue";
import index from "./hv-rule-index.json";

describe("mechanism analysis", () => {
  it("orders stages inside a tick and isolates reused slots and unconfirmed generations", () => {
    const base = {
      game: "A",
      unitSlot: 4,
      unitStamp: 3,
      simTicks: 50,
      ruleId: 1,
      ruleIndex: 8,
    };
    const { stories } = analyzeMechanisms([
      { ...base, channel: "simulation.effect" },
      { ...base, channel: "simulation.condition" },
      { ...base, channel: "simulation.rule", unitStamp: 4 },
      { ...base, channel: "simulation.rule", unitStamp: null },
      { ...base, channel: "simulation.rule", unitStamp: null },
    ]);
    expect(stories).toHaveLength(4);
    expect(
      stories.find((s) => s.steps.length === 2)?.steps.map((s) => s.stage),
    ).toEqual(["condition", "effect"]);
  });

  it("resolves a configured successor to a separately observed later entry only for the same subject", () => {
    const id = (name: string) =>
      Object.entries(index).find(([, r]) => r.name === name)![0];
    const first = id("VillainGarage_Destroy"),
      next = id("VillainGarage_Destroy_CheckUnlock");
    const base = {
      channel: "simulation.rule",
      game: "A",
      unitSlot: 9,
      unitStamp: 4,
      simTicks: 20,
    };
    const { stories } = analyzeMechanisms([
      { ...base, ruleId: first },
      { ...base, ruleId: next, simTicks: 30 },
      { ...base, ruleId: next, unitStamp: 3, simTicks: 21 },
    ]);
    expect(
      laterRuleEntry(
        stories,
        stories.find((s) => s.subject === first)!,
        next,
      )?.row.simTicks,
    ).toBe(30);
  });

  it("reads exported arrays and session JSONL and rejects malformed rows", async () => {
    const rows = [{ channel: "asset.resource", sequence: 1 }];
    expect(await importMechanismLog(JSON.stringify(rows), "a")).toEqual(rows);
    expect(
      await importMechanismLog(
        '{"channel":"openscp.session","version":1}\n' + JSON.stringify(rows[0]),
        "b",
      ),
    ).toEqual(rows);
    await expect(
      importMechanismLog('{"channel":"event"}\n{', "bad"),
    ).rejects.toThrow();
  });

  it("freezes the analysis only, imports real condition evidence and resumes the latest live window", async () => {
    const base = {
      channel: "asset.resource",
      unitSlot: 2,
      unitStamp: 4,
      resourceId: 55,
      name: "Stock",
      before: { amount: 5, capacity: 10 },
    };
    const w = mount(Card, {
      props: { rows: [{ ...base, after: { amount: 0, capacity: 10 } }] },
      global: { plugins: [i18n] },
    });
    const click = (name: string) =>
      w
        .findAll("button")
        .find((b) => b.text() === name)!
        .trigger("click");
    try {
      expect(w.text()).toContain("库存为零");
      await click("暂停分析");
      await w.setProps({
        rows: [{ ...base, after: { amount: 10, capacity: 10 } }],
      });
      expect(w.text()).toContain("库存为零");
      w.getComponent(LocalFilePicker).vm.$emit("select", {
        name: "rules.json",
        size: 100,
        text: async () => JSON.stringify([conditions[0]]),
      });
      await flushPromises();
      expect(w.text()).toContain("引擎判定条件未通过");
      expect(w.text()).toContain("0x01f70557");
      i18n.global.locale.value = "en-US";
      await flushPromises();
      expect(w.text()).toContain("The engine rejected");
      await click("Return to live analysis");
      expect(w.text()).toContain("reached the observed capacity");
    } finally {
      i18n.global.locale.value = "zh-CN";
      w.unmount();
    }
  });
});
