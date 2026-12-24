import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { mount, flushPromises } from "@vue/test-utils";
import { createPinia } from "pinia";
import { defineComponent, h, nextTick } from "vue";
import { expect, it, vi, afterEach } from "vitest";
import { i18n } from "@/locales";
import { buildDiagnosticsZh, buildDiagnosticsEn } from "@/locales/build-diagnostics";
import { buildStageLabel } from "@/lib/buildStageLabel";
import { useBuildFeedback } from "./useBuildFeedback";
import BuildActionsPanel from "./BuildActionsPanel.vue";

const api = vi.hoisted(() => ({
  list: vi.fn().mockResolvedValue([]),
  reveal: vi.fn().mockResolvedValue(undefined),
}));
vi.mock("@/api", () => ({
  tauriApi: { buildQueue: { list: api.list }, workspace: { codeOpenInExplorer: api.reveal } },
  isTauri: () => false,
}));
vi.mock("@/api/tauri", () => ({ subscribe: async () => () => {} }));
const original = i18n.global.locale.value;
afterEach(() => {
  i18n.global.locale.value = original;
});
it("reveals only completed outputs without toggling the job details", async () => {
  i18n.global.locale.value = "zh-CN";
  api.list.mockResolvedValueOnce(["failed", "running", "queued", "finished", "finished"].map((status, i) => ({
    id: String(i), status, events: [], submittedAtMs: 1, durationMs: 2,
    result: i === 4
      ? { path: "\\\\?\\D:\\mods\\demo\\.build\\4\\region-save" }
      : { distribution: { path: ".build/releases/a.scmod" }, path: ".build/3/a.package" },
  })));
  const view = mount(BuildActionsPanel, {
    props: { project: "D:/mods/demo", projectRelPath: "demo" },
    global: { plugins: [i18n, createPinia()], stubs: { FIcon: true } },
  });
  await flushPromises();
  const buttons = view.findAll(".reveal-artifact");
  expect(buttons).toHaveLength(2);
  expect(buttons[0].attributes("title")).toBe("打开构建产物所在位置");
  await buttons[0].trigger("click");
  expect(api.reveal).toHaveBeenCalledWith("demo", ".build/releases/a.scmod");
  expect(view.find(".job-detail").exists()).toBe(false);
  i18n.global.locale.value = "en-US";
  await nextTick();
  expect(buttons[0].attributes("aria-label")).toBe("Show build output in file manager");
  api.reveal.mockRejectedValueOnce(new Error("missing release"));
  await buttons[0].trigger("click");
  await flushPromises();
  expect(api.reveal).toHaveBeenLastCalledWith("demo", ".build/3/a.package");
  await buttons[1].trigger("click");
  expect(api.reveal).toHaveBeenLastCalledWith("demo", ".build/4/region-save");
  view.unmount();
});

const cases = [
  ["camera::package", "camera_project_readback_failed"],
  ["filter::package", "filter_source_changed"],
  ["numeric::package", "numericStudio.errors.sourceChanged"],
  ["road::compile", "road_menu_category_missing"],
  ["map::saved_project", "map.routes.zeroLength: route-0"],
  ["map::saved_project", "mapEditor.cityOverlap"],
  ["map::saved_project", "mapEditor.invalidSeaLevel"],
  ["map::saved_project", "map_registry: Map package registry differs"],
  ["map::saved_project", "Authored city fields do not match the requested grid"],
  ["map::saved_project", "Unexpected ED tile size for ResourceId"],
  ["map::saved_project", "Generated bootstrap failed readback [city/size] layer=12345678 expected=256 actual=128"],
  ["map::saved_project", "City bootstrap uid=1026: Multi-city bootstrap readback mismatch [units] expected=2 actual=1"],
  ["road::compile", "road_bridge_filter_invalid"],
  ["distribution::clean", "os error 32"],
  ["distribution::package", "os error 112"],
  ["project-preflight", "cycle: Dependencies contain a cycle or missing node"],
  ["insert-textures", "unexpected diagnostic"],
  ["map::saved_project", "mapEditor.routeKindUnverified"],
  ["map_resources::preflight", "Save a resource edit before building"],
  ["map_resources::patch", "Invalid city wind arrow"],
  ["map_resources::verify", "WindDirection verification failed"],
  ["vanilla-variant", "vanilla_variant_schema_invalid"],
  ["distribution::clean", "artifact_size_limit"],
  ["distribution::package", "native_hash_mismatch"],
  ["project-preflight", "BUILD_QUEUE_TIMEOUT"],
  [
    "compute-identity",
    "ANNEX Oracle-D: [scene-semantics] enlarge the Lot to at least 136.78 on both axes",
  ],
];
it("translates stages and actual diagnostics without remounting", async () => {
  i18n.global.locale.value = "zh-CN";
  const host = defineComponent({
    setup() {
      const { buildError } = useBuildFeedback();
      return () =>
        h(
          "div",
          cases.flatMap(([stage, message]) => [
            h("p", buildStageLabel(stage, i18n.global.t)),
            h("p", buildError("[" + stage + "] " + message)),
          ]),
        );
    },
  });
  const view = mount(host, { global: { plugins: [i18n] } });
  for (const item of view.findAll("p")) {
    expect(item.text()).toMatch(/[一-龥]/);
    expect(item.text()).not.toMatch(/::|_[a-z]|原始诊断|buildStages\./);
  }
  i18n.global.locale.value = "en-US";
  await nextTick();
  for (const item of view.findAll("p")) {
    expect(item.text()).not.toMatch(
      /[一-龥]|::|_[a-z]|raw diagnostics|buildStages\./,
    );
  }
  view.unmount();
});

it("changes the build hint, button and tooltip with project kind and language", async () => {
  i18n.global.locale.value = "zh-CN";
  const view = mount(BuildActionsPanel, {
    props: { project: "saved" },
    global: { plugins: [i18n, createPinia()], stubs: { FIcon: true } },
  });
  await flushPromises();
  for (const [kind, word] of Object.entries({
    camera: "镜头",
    picture_filter: "滤镜",
    road: "道路",
    map: "地图",
    numeric_tuning: "数值",
    map_resources: "资源",
    vanilla_variant: "变体",
  })) {
    await view.setProps({ kind });
    expect(view.get(".hero-note").text()).toContain(word);
    const button = view.get(".build-button");
    expect(button.attributes("title")).toBe(button.get("small").text());
    expect(button.text()).not.toContain("场景和行为");
    i18n.global.locale.value = "en-US";
    await nextTick();
    expect(view.get(".hero-note").text() + button.text()).not.toMatch(
      /[一-龥]|buildStages\./,
    );
    i18n.global.locale.value = "zh-CN";
    await nextTick();
  }
  view.unmount();
});

it("explains historical map failures without guessing and identifies the new failing field", async () => {
  i18n.global.locale.value = "zh-CN";
  const host = defineComponent({
    setup() {
      const { buildError } = useBuildFeedback();
      return () => h("div", [
        h("p", buildError("Generated bootstrap failed readback")),
        h("p", buildError("Generated bootstrap failed readback [city/size] layer=1D52BE3E expected=256 actual=128")),
        h("p", buildError("City bootstrap uid=1026: Multi-city bootstrap readback mismatch [units] expected=2 actual=1")),
        h("p", buildError("road_bridge_filter_missing")),
      ]);
    },
  });
  const view = mount(host, { global: { plugins: [i18n] } });
  expect(view.findAll("p")[0].text()).toContain("未注明");
  expect(view.findAll("p")[1].text()).toMatch(/城市.*1D52BE3E.*256.*128/);
  expect(view.findAll("p")[2].text()).toMatch(/1026.*2.*1/);
  expect(view.findAll("p")[3].text()).toContain("桥梁");
  i18n.global.locale.value = "en-US";
  await nextTick();
  expect(view.text()).not.toMatch(/[一-龥]|buildStages\.|Generated bootstrap/);
  expect(view.findAll("p")[1].text()).toMatch(/1D52BE3E.*256.*128/);
  view.unmount();
});

it("resolves backend asset, map, tuning, camera, filter and road error codes in both locales", () => {
  const codes = new Set<string>();
  for (const root of ["src-tauri/src", "crates/sc-map/src"]) {
    for (const file of readdirSync(root, { recursive: true, encoding: "utf8" })) {
      if (!file.endsWith(".rs")) continue;
      const source = readFileSync(join(root, file), "utf8");
      if (file.includes("asset_build_m1") && !file.includes("test")) {
        for (const match of source.matchAll(/"((?:BEHAVIOR|CASINO|COMMERCIAL|CONTAINER|CONTROLNET|DECAL|FUSION|HOTEL|MEGA_TOWER|OFFICE|PANEL|RESIDENCE|TOURISM|VEHICLE_PATH)_[A-Z_]+)(?::|")/g)) {
          codes.add(match[1]);
        }
      }
      for (const match of source.matchAll(/"((?:mapEditor\.|map\.\w+\.|numericStudio\.errors\.|camera_|filter_|road_)\w+)"/g)) {
        codes.add(match[1]);
      }
    }
  }
  expect(codes.size).toBeGreaterThan(300);
  const view = mount(defineComponent({
    setup() {
      const { buildError } = useBuildFeedback();
      return { buildError };
    },
    render: () => null,
  }), { global: { plugins: [i18n] } });
  for (const locale of ["zh-CN", "en-US"] as const) {
    i18n.global.locale.value = locale;
    for (const code of codes) {
      const text = view.vm.buildError(code);
      expect(text, code).not.toBe(i18n.global.t("buildStages.failed"));
      expect(text, code).not.toContain(code);
      expect(text, code).not.toMatch(/未知构建错误|Unknown build error/);
      expect(/[一-龥]/.test(text), code).toBe(locale === "zh-CN");
    }
  }
  view.unmount();
});

it("explains a missing performance position in the job and preserves the raw diagnostic",async()=>{
  const error="[scene-semantics] [performance] willis-195CD654 requires anchor 3B8ADFE0";
  api.list.mockResolvedValueOnce([{id:"failed-show",status:"failed",submittedAtMs:1,error,events:[]}]);
  i18n.global.locale.value="zh-CN";
  const view=mount(BuildActionsPanel,{
    props:{project:"D:/mods/demo",projectRelPath:"demo"},
    global:{plugins:[i18n,createPinia()],stubs:{FIcon:true}},
  });
  try {
    await flushPromises();
    if(!view.find(".stage-error").exists())await view.get(".run-row").trigger("click");
    expect(view.get(".stage-error").text()).toContain("威利斯大厦");
    expect(view.get(".stage-error").text()).toContain("4 个指定站位");
    expect(view.get(".diagnostic-body").text()).toBe(error);
    i18n.global.locale.value="en-US";
    await nextTick();
    expect(view.get(".stage-error").text()).toContain("Willis Tower");
  } finally {view.unmount()}
});

it("keeps map causes visible across language changes, including unknown writer errors", async () => {
  i18n.global.locale.value = "zh-CN";
  const view = mount(defineComponent({
    setup() {
      const { buildError } = useBuildFeedback();
      return () => h("div", [
        h("p", buildError("[map::saved_project] Missing open highway approach")),
        h("p", buildError("Ambiguous highway exit", "map::saved_project")),
        h("p", buildError("map_dependency: Missing map source D:/My Game/terrain.package\nmap.routes.zeroLength: h-12", "map::saved_project")),
        h("p", buildError("[map::saved_project] Unexpected record 417")),
        h("p", buildError("metadata: Missing author", "map::saved_project")),
        h("p", buildError("Missing version", "map::saved_project")),
        h("p", buildError("map_recipe: Expected four nonempty map labels for zh-TW")),
      ]);
    },
  }), { global: { plugins: [i18n] } });
  expect(view.text()).toContain("缺少「作者」。请打开 package.json → 基础配置");
  expect(view.text()).toContain("缺少「版本」");
  expect(view.text()).toContain("package.json → 词条 → zh-TW");
  expect(view.text()).toContain("80 米内没有");
  expect(view.text()).toContain("多个可用端点");
  expect(view.text()).toContain("D:/My Game/terrain.package");
  expect(view.text()).toContain("h-12");
  expect(view.text()).toContain("构建器返回「Unexpected record 417」");
  i18n.global.locale.value = "en-US";
  await nextTick();
  expect(view.text()).toContain("Missing Author. Open package.json → General");
  expect(view.text()).toContain("within 80 m");
  expect(view.text()).toContain("Multiple highway ends");
  expect(view.text()).toContain("Unexpected record 417");
  expect(view.text()).not.toMatch(/[一-龥]|map::saved_project|buildStages\./);
  view.unmount();
});

it("pairs the Actions summary with the actual shader failure in both languages", async () => {
  const raw = "map_dependency: Unsupported retail shader library 0469A3F7:40212004:00000001: " + "a".repeat(64);
  api.list.mockResolvedValueOnce([{ id: "shader", status: "failed", submittedAtMs: 1, error: null,
    events: [{ stage: "map::saved_project", kind: { type: "failed" }, detail: raw }] }]);
  i18n.global.locale.value = "zh-CN";
  const view = mount(BuildActionsPanel, { props: { project: "demo", kind: "map" },
    global: { plugins: [i18n, createPinia()], stubs: { FIcon: true } } });
  try {
    await flushPromises();
    if (!view.find(".stage-error").exists()) await view.get(".run-row").trigger("click");
    for (const language of ["zh-CN", "en-US"] as const) {
      i18n.global.locale.value = language;
      await nextTick();
      const summary = view.get(".stage-error").text();
      expect(summary).toContain(language === "zh-CN" ? "不支持此着色器库" : "Unsupported shader library");
      expect(summary).toContain("SimCity_App.package");
      expect(summary).toContain("SHA-256");
      expect(summary).not.toMatch(/高速|尺寸|highway|city size/i);
      expect(view.get(".diagnostic-body").text()).toBe(raw);
    }
  } finally { view.unmount(); }
});

it("never diagnoses an unknown error from the stage, wrapper or code prefix", () => {
  const view = mount(defineComponent({
    setup: useBuildFeedback, render: () => null,
  }), { global: { plugins: [i18n] } });
  for (const locale of ["zh-CN", "en-US"] as const) {
    i18n.global.locale.value = locale;
    for (const stage of new Set(cases.map(([stage]) => stage))) {
      for (const reason of ["map_recipe: unrecognized", "PANEL_RUNTIME_FUTURE", "road_bridge_future", "camera_project_future", "unrecognized 427"]) {
        expect(view.vm.buildError(reason, stage)).toBe(i18n.global.t("buildStages.unknownFailure", { reason }));
      }
    }
    const messages = locale === "zh-CN" ? buildDiagnosticsZh : buildDiagnosticsEn;
    for (const [code, expected] of Object.entries(messages)) {
      expect(view.vm.buildError(code), code).toBe(expected);
      expect(/[一-龥]/.test(expected), code).toBe(locale === "zh-CN");
    }
    expect(view.vm.buildError("output: unknown 427")).toContain("unknown 427");
    expect(view.vm.buildError("output: Exactly one output is required")).toBe(i18n.global.t("buildStages.nodeOutput"));
    expect(view.vm.buildError("unsupport retail shader lib")).toBe(i18n.global.t("buildStages.shaderUnsupported"));
    const text = view.vm.buildError("Missing retail shader library\nUnsupported retail RenderScript 0469\nopaque 411", "map::saved_project");
    expect(text).toContain(i18n.global.t("buildStages.shaderMissing"));
    expect(text).toContain(i18n.global.t("buildStages.renderScriptUnsupported"));
    expect(text).toContain("opaque 411");
    expect(view.vm.buildError("road_identity_collision")).toContain(locale === "zh-CN" ? "编号冲突" : "IDs collide");
    expect(view.vm.buildError("PANEL_PROPERTY_READBACK")).toContain(locale === "zh-CN" ? "属性回读" : "property readback");
  }
  view.unmount();
});
