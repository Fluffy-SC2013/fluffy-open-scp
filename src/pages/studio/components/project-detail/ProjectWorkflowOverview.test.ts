import { flushPromises, mount } from "@vue/test-utils";
import { afterEach, expect, it, vi } from "vitest";
import { i18n } from "@/locales";
import Overview from "./ProjectWorkflowOverview.vue";
const mock = vi.hoisted(() => ({ builds: vi.fn(), distribution: vi.fn() }));
vi.mock("./projectWorkflowAdapter", () => ({ projectWorkflowAdapter: { readBuild: mock.builds, readDistribution: mock.distribution } }));
const views: ReturnType<typeof mount>[] = [];
const project = { id: 1, name: "Filter", relPath: "Filter", folderPath: "D:/mods/Filter", folderExists: true, status: "active" as const, createdAt: 0, updatedAt: 0 };
function setup() {
  const view = mount(Overview, { props: { project, kind: "picture_filter" }, global: { plugins: [i18n] } }); views.push(view); return view;
}
afterEach(() => { views.splice(0).forEach(view => view.unmount()); vi.resetAllMocks(); i18n.global.locale.value = "zh-CN"; });
it("shows actionable raw build failure, never treats an old archive as latest output, and navigates without compiling", async () => {
  mock.builds.mockResolvedValue({ status: "failed", error: "filter_source_missing: native detail" });
  mock.distribution.mockResolvedValue({ enabled: true, hasArtifact: true, installable: true, needsSaveDirectory: false });
  const view = setup(); await flushPromises();
  expect(view.text()).toContain("filter_source_missing: native detail");
  expect(view.text()).toContain("已有旧产物不代表最新内容可用");
  await view.get("footer button").trigger("click"); expect(view.emitted("navigate")?.[0]).toEqual(["actions"]);
  i18n.global.locale.value = "en-US"; await flushPromises();
  expect(view.text()).toContain("Latest build failed"); expect(view.text()).toContain("Unsaved editor changes are not included");
});
it("distinguishes a saved build and installable archive from having installed or run the game", async () => {
  mock.builds.mockResolvedValue({ status: "finished", error: null });
  mock.distribution.mockResolvedValue({ enabled: true, hasArtifact: true, installable: true, needsSaveDirectory: false });
  const view = setup(); await flushPromises();
  expect(view.text()).toContain("有可安装包"); expect(view.text()).not.toContain("已安装");
  await view.get("footer button").trigger("click"); expect(view.emitted("navigate")?.[0]).toEqual(["settings"]);
});
it("preserves read failures with a retry action and disables actions only while loading", async () => {
  mock.builds.mockRejectedValueOnce(new Error("history failed")).mockResolvedValueOnce(null);
  mock.distribution.mockRejectedValueOnce(new Error("archive failed")).mockResolvedValueOnce({ enabled: false, hasArtifact: false, installable: false, needsSaveDirectory: false });
  const view = setup(); await flushPromises();
  expect(view.findAll('[role="alert"]')).toHaveLength(2);
  expect(view.text()).toContain("history failed"); expect(view.text()).toContain("archive failed");
  await view.get("header button").trigger("click"); await flushPromises();
  expect(view.findAll('[role="alert"]')).toHaveLength(0); expect(view.text()).toContain("未生成 SCMOD");
});

it("renders the filter steps with optional publishing, supports keyboard activation, and switches live language", async () => {
  mock.builds.mockResolvedValue(null);
  mock.distribution.mockResolvedValue({ enabled: true, hasArtifact: false, installable: false, needsSaveDirectory: false });
  const view = setup(); await flushPromises();
  const steps = view.findAll("[data-step]");
  expect(steps.map(step => step.attributes("data-step"))).toEqual(["addFilter", "filterBase", "filterParameters", "publication"]);
  expect(steps[3]!.text()).toContain("可选");
  expect(steps[3]!.text()).toContain("发布与安装");
  await steps[0]!.get("button").trigger("click");
  await steps[3]!.get("button").trigger("keydown", { key: "Enter" });
  expect(view.emitted("navigate")).toEqual([["develop"], ["settings"]]);
  i18n.global.locale.value = "en-US"; await flushPromises();
  expect(view.text()).toContain("Choose a base filter");
  expect(view.text()).toContain("Optional");
});
