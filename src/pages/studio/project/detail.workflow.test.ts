import { flushPromises, shallowMount } from "@vue/test-utils";
import { afterEach, expect, it, vi } from "vitest";
import { i18n } from "@/locales";
import Detail from "./detail.vue";
const state = vi.hoisted(() => ({
  query: {} as Record<string, string>, replace: vi.fn(),
  project: { id: 1, name: "Existing", relPath: "Existing", folderPath: "D:/mods/Existing", folderExists: true, status: "active", createdAt: 0, updatedAt: 0 },
}));
vi.mock("vue-router", () => ({ useRoute: () => ({ params: { id: "1" }, query: state.query }), useRouter: () => ({ replace: state.replace, push: vi.fn() }) }));
vi.mock("@/api", () => ({ isTauri: () => true, tauriApi: { workspace: {
  codeReadText: async () => ({ content: JSON.stringify({ mod_type: "assets" }) }), vanillaVariantPowerFields: async () => ({}),
} } }));
vi.mock("@/stores/modProjects", () => ({ useModProjectsStore: () => ({ projects: [state.project], groups: [], groupName: () => "", loadAll: vi.fn() }) }));
afterEach(() => { state.query = {}; vi.clearAllMocks(); i18n.global.locale.value = "zh-CN"; });
function setup() { return shallowMount(Detail, { global: { plugins: [i18n], stubs: { RouterLink: true } } }); }
it("opens a task overview by default while preserving source files in advanced tools", async () => {
  const view = setup(); await flushPromises();
  try {
    expect(view.findComponent({ name: "ProjectWorkflowOverview" }).exists()).toBe(true);
    expect(view.findComponent({ name: "ProjectRepoCodeTab" }).exists()).toBe(false);
    expect(view.get(".advanced-tools").attributes("open")).toBeUndefined();
    expect(view.findAll(".repo-tabs:not(.advanced-tabs) [role=tab]").map(item => item.text())).toEqual(["概览", "编辑", "构建", "发布与安装"]);
    expect(view.get('.advanced-tabs [data-tab="code"]').text()).toBe(i18n.global.t("studio.repo.tabCode"));
    view.getComponent({ name: "ProjectWorkflowOverview" }).vm.$emit("navigate", "develop"); await flushPromises();
    expect(view.findComponent({ name: "CodeWorkbench" }).exists()).toBe(true);
    expect(state.replace).toHaveBeenCalledWith({ query: { tab: "develop" } });
  } finally { view.unmount(); }
});
it.each(["code", "develop", "actions", "settings", "capture"])("keeps the existing %s deep link", async tab => {
  state.query = { tab };
  const view = setup(); await flushPromises();
  try {
    expect(view.get(`[data-tab="${tab}"]`).attributes("aria-selected")).toBe("true");
    if (tab === "code" || tab === "capture") expect(view.get(".advanced-tools").attributes("open")).toBeDefined();
  } finally { view.unmount(); }
});
it("supports keyboard movement through primary tasks and keeps language switching live", async () => {
  const view = setup(); await flushPromises();
  try {
    await view.get('[data-tab="overview"]').trigger("keydown", { key: "ArrowRight" }); await flushPromises();
    expect(view.get('[data-tab="develop"]').attributes("aria-selected")).toBe("true");
    i18n.global.locale.value = "en-US"; await flushPromises();
    expect(view.get('[data-tab="develop"]').text()).toBe("Edit");
    expect(view.get('[data-tab="settings"]').text()).toBe("Publish & install");
  } finally { view.unmount(); }
});
