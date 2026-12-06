import { mount } from "@vue/test-utils";
import { expect, it } from "vitest";
import { i18n } from "@/locales";
import ProjectDashboard from "./ProjectDashboard.vue";

it("preserves each day's created/updated counts and zero values in the contribution calendar", async () => {
  const view = mount(ProjectDashboard, {
    props: { stats: {
      total: 3, diskBytes: 1024, groupCounts: [{ name: "Assets", count: 3 }],
      statusCounts: [{ status: "active", count: 3 }],
      recentActivity: [0, 1, 2].map((index) => ({
        dayStartMs: Date.UTC(2026, 11, index + 1), created: index, updated: index,
      })),
    } },
    global: { plugins: [i18n] },
  });
  const previous = i18n.global.locale.value;
  try {
    i18n.global.locale.value = "zh-CN";
    await view.vm.$nextTick();
    const days = view.findAll("[data-activity-day]");
    expect(days).toHaveLength(3);
    expect(days[0]!.attributes("aria-label")).toContain("创建 0 / 更新 0");
    expect(days[0]!.attributes("data-level")).toBe("0");
    expect(view.findAll(".level--1").length).toBeGreaterThan(300);
    expect(days[2]!.attributes("aria-label")).toContain("创建 2 / 更新 2");
    i18n.global.locale.value = "en-US";
    await view.vm.$nextTick();
    expect(view.findAll("[data-activity-day]")[2]!.attributes("aria-label")).toContain("Created 2 / Updated 2");
  } finally { i18n.global.locale.value = previous; view.unmount(); }
});
