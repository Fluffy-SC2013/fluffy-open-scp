import { flushPromises, mount } from "@vue/test-utils";
import { createI18n } from "vue-i18n";
import { beforeEach, describe, expect, it, vi } from "vitest";
import ScmodInstallButton from "./ScmodInstallButton.vue";
import ProjectDistributionSettings from "./ProjectDistributionSettings.vue";
import { distributionZh, distributionEn } from "@/locales/distribution";

const mocks = vi.hoisted(() => ({
  status: vi.fn(),
  save: vi.fn(),
  install: vi.fn(),
  pick: vi.fn(),
  success: vi.fn(),
  error: vi.fn(),
}));
vi.mock("@/api/distribution", () => ({ distributionApi: mocks }));
vi.mock("@/api/tauri", () => ({
  subscribe: vi.fn().mockResolvedValue(() => {}),
}));
vi.mock("@/api", () => ({
  tauriApi: { workspace: { pickDirectory: mocks.pick } },
}));
vi.mock("@/composables/useToast", () => ({
  useToast: () => ({ success: mocks.success, error: mocks.error }),
}));
const baseline = {
  enabled: true,
  revision: "r1",
  deploymentDirectory: "D:/game/SimCityData",
  artifact: ".build/releases/example.scmod",
  installable: true,
};
const setup = () =>
  createI18n({
    legacy: false,
    locale: "zh-CN",
    messages: {
      "zh-CN": { distribution: distributionZh },
      "en-US": { distribution: distributionEn },
    },
  });
const stubs = {
  FIcon: true,
  Switch: {
    props: ["modelValue", "disabled"],
    emits: ["update:modelValue"],
    template:
      '<button role="switch" :disabled="disabled" :aria-checked="modelValue" @click="$emit(\'update:modelValue\', !modelValue)" />',
  },
};

describe("SCMOD installation controls", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mocks.status.mockResolvedValue({ ...baseline });
    mocks.save.mockResolvedValue({ ...baseline, revision: "r2" });
    mocks.install.mockResolvedValue({
      directory: baseline.deploymentDirectory,
      installed: ["OpenSCP_hash.package"],
      archive: "D:/game/test-archive",
    });
    vi.spyOn(window, "confirm").mockReturnValue(true);
  });
  it.each([
    { ...baseline, enabled: false },
    { ...baseline, artifact: null, installable: false },
    { ...baseline, installable: false },
  ])(
    "disables installation without both the option and artifact",
    async (state) => {
      mocks.status.mockResolvedValue(state);
      const wrapper = mount(ScmodInstallButton, {
        props: { project: "map" },
        global: { plugins: [setup()], stubs },
      });
      expect(wrapper.get("button").attributes("disabled")).toBeDefined();
      await flushPromises();
      expect(wrapper.get("button").attributes("disabled")).toBeDefined();
      await wrapper.get("button").trigger("click");
      expect(mocks.install).not.toHaveBeenCalled();
      wrapper.unmount();
    },
  );
  it("installs the selected artifact and follows language changes", async () => {
    const i18n = setup();
    const wrapper = mount(ScmodInstallButton, {
      props: { project: "map" },
      global: { plugins: [i18n], stubs },
    });
    await flushPromises();
    expect(wrapper.get("button").attributes("disabled")).toBeUndefined();
    expect(wrapper.text()).toContain("安装");
    i18n.global.locale.value = "en-US";
    await flushPromises();
    expect(wrapper.text()).toContain("Install");
    await wrapper.get("button").trigger("click");
    await flushPromises();
    expect(mocks.install).toHaveBeenCalledWith("map", baseline.artifact);
    expect(window.confirm).toHaveBeenCalledWith(
      expect.stringContaining(baseline.deploymentDirectory),
    );
    wrapper.unmount();
  });
  it("does not install when cancelled or when the project is building", async () => {
    const wrapper = mount(ScmodInstallButton, {
      props: { project: "map", building: true },
      global: { plugins: [setup()], stubs },
    });
    await flushPromises();
    expect(wrapper.get("button").attributes("disabled")).toBeDefined();
    await wrapper.setProps({ building: false });
    vi.mocked(window.confirm).mockReturnValue(false);
    await wrapper.get("button").trigger("click");
    expect(mocks.install).not.toHaveBeenCalled();
    wrapper.unmount();
  });
  it("saves a manually entered directory and disabled option with project revision", async () => {
    const wrapper = mount(ProjectDistributionSettings, {
      props: { project: "map" },
      global: { plugins: [setup()], stubs },
    });
    await flushPromises();
    await wrapper.get("input").setValue("D:/custom/SimCityData");
    await wrapper.get('[role="switch"]').trigger("click");
    const save = wrapper
      .findAll("button")
      .find((button) => button.text() === "保存安装设置")!;
    await save.trigger("click");
    await flushPromises();
    expect(mocks.save).toHaveBeenCalledWith({
      project: "map",
      revision: "r1",
      enabled: false,
      deploymentDirectory: "D:/custom/SimCityData",
      presentation: { avatar: null, gallery: [] },
    });
    wrapper.unmount();
  });
});
