import { flushPromises, mount } from "@vue/test-utils";
import { afterEach, expect, it, vi } from "vitest";
import { i18n } from "@/locales";
import Overview from "./ProjectWorkflowOverview.vue";
const mock = vi.hoisted(() => ({ builds: vi.fn(), distribution: vi.fn(), saved: vi.fn() }));
vi.mock("./projectWorkflowAdapter", () => ({ projectWorkflowAdapter: { readBuild: mock.builds, readDistribution: mock.distribution, readAuthoring: mock.saved } }));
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
  expect(steps.map(step => step.attributes("data-step"))).toEqual(["filterSource", "addFilter", "filterBase", "filterParameters", "publication"]);
  expect(steps[4]!.text()).toContain("可选");
  expect(steps[4]!.text()).toContain("发布与安装");
  await steps[0]!.get("button").trigger("click");
  await steps[4]!.get("button").trigger("keydown", { key: "Enter" });
  expect(view.emitted("navigate")).toEqual([["develop"], ["settings"]]);
  i18n.global.locale.value = "en-US"; await flushPromises();
  expect(view.text()).toContain("Choose a base filter");
  expect(view.text()).toContain("Optional");
});

it("rechecks saved map fields, labels, render sources and terrain without building", async () => {
  mock.builds.mockResolvedValue(null);
  mock.distribution.mockResolvedValue({ enabled: true, hasArtifact: false });
  const evidence = {
    manifest: { mod_type: "map", name: "Bay", version: "1.0", author: " " },
    document: { generation: { mode: "empty" }, sideMeters: 8192,
      cities: [{ size: 8192, x: 0, y: 0 }], routes: [{ kind: "highway", vertices: [[0,0,0], [20,10,0]] }] },
    mapChecks: {
      labels: { "zh-CN": ["湾", "地图", "东", "城市"], "en-US": ["Bay", "", "East", "City"] },
      language: "en-US", sources: { app: "app", game: "game", terrain: "terrain", ep1: "ep1", locale: "locale" },
      scripts: true, render: "Unsupported retail shader library TGI: hash", images: { thumb: true },
    },
  };
  mock.saved.mockResolvedValue(evidence);
  const view = setup();
  await flushPromises();
  const card = () => view.get(".config-check");
  const missing = () => card().findAll('[data-check="missing"]').map(row => row.text()).join(" ");
  expect(missing()).toMatch(/作者.*地形.*en-US.*地区说明/);
  expect(card().text()).toContain("package.json → 基础配置");
  expect(card().text()).toContain("package.json → 游戏资源准备");
  expect(card().text()).toContain("不支持此着色器库");
  expect(card().text()).not.toContain("高速公路连接，保存后重试");
  expect(view.get('[data-step="mapTerrain"]').text()).not.toContain("已有保存配置");
  expect(view.get('[data-step="mapImages"]').text()).toContain("已有保存配置");
  await card().get(".check-group button").trigger("click");
  expect(view.emitted("navigate")).toEqual([["develop"]]);
  evidence.manifest.author = "Editor";
  evidence.document.generation.mode = "noise";
  evidence.mapChecks.labels["en-US"][1] = "Map";
  evidence.mapChecks.render = "";
  await card().get(".check-head button").trigger("click");
  await flushPromises();
  expect(mock.saved).toHaveBeenCalledTimes(2);
  expect(missing()).toBe("");
  expect(card().find('[data-check="invalid"]').exists()).toBe(false);
  expect(card().find('[data-check="unused"]').exists()).toBe(true);
  i18n.global.locale.value = "en-US";
  await flushPromises();
  expect(card().text()).toContain("Check again");
  expect(card().text()).toContain("package.json → General");
  expect(card().text()).not.toMatch(/[一-龥]|mapEditor\.|studioWorkflow\./);
});
