import { mount, flushPromises } from "@vue/test-utils";
import { createPinia } from "pinia";
import { defineComponent, h, nextTick } from "vue";
import { expect, it, vi, afterEach } from "vitest";
import { i18n } from "@/locales";
import { buildStageLabel } from "@/lib/buildStageLabel";
import { useBuildFeedback } from "./useBuildFeedback";
import BuildActionsPanel from "./BuildActionsPanel.vue";

vi.mock("@/api", () => ({
  tauriApi: { buildQueue: { list: async () => [] } },
  isTauri: () => false,
}));
vi.mock("@/api/tauri", () => ({ subscribe: async () => () => {} }));
const original = i18n.global.locale.value;
afterEach(() => {
  i18n.global.locale.value = original;
});
const cases = [
  ["camera::package", "camera_project_readback_failed"],
  ["filter::package", "filter_source_changed"],
  ["numeric::package", "numericStudio.errors.sourceChanged"],
  ["road::compile", "road_menu_category_missing"],
  ["map::saved_project", "mapEditor.cityOverlap"],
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
