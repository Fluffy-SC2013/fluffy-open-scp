import { mount } from "@vue/test-utils";
import { expect, it } from "vitest";
import { i18n } from "@/locales";
import HourlyCharts from "./HourlyCharts.vue";
import { analyzeMechanisms } from "./mechanismAnalysis";

it("bins observations across midnight and measures intervals in game minutes", () => {
  const { stories } = analyzeMechanisms([86340, 60, 120, null].map(gameClockSeconds => ({
    channel: "asset.resource", unitSlot: 1, unitStamp: 1, gameClockSeconds
  })));
  const cards = mount(HourlyCharts, { props: { stories }, global: { plugins: [i18n] } }).findAll("section");
  expect(cards[0].findAll("title").map(el => el.text().split(" · ").at(-1))).toEqual(["1","2"]);
  expect(cards[1].get("title").text()).toMatch(/^D2 · 00:00 .*1\.5$/);
});
