import { flushPromises, mount } from "@vue/test-utils";
import { createI18n } from "vue-i18n";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import ScmodInstallButton from "./ScmodInstallButton.vue";
import ProjectDistributionSettings from "./ProjectDistributionSettings.vue";
import ModPresentationForm from "./ModPresentationForm.vue";
import { flushProjectWrites } from "@/lib/project-writes";
import { distributionZh, distributionEn } from "@/locales/distribution";

const mocks = vi.hoisted(() => ({
  status: vi.fn(),
  save: vi.fn(),
  install: vi.fn(),
  pick: vi.fn(),
  success: vi.fn(),
  error: vi.fn(),
  warning: vi.fn(),
  info: vi.fn(),
}));
vi.mock("@/api/distribution", () => ({ distributionApi: mocks }));
vi.mock("@/api/tauri", () => ({
  subscribe: vi.fn().mockResolvedValue(() => {}),
}));
vi.mock("@/api", () => ({
  tauriApi: { workspace: { pickDirectory: mocks.pick } },
}));
vi.mock("@/composables/useToast", () => ({
  useToast: () => ({
    success: mocks.success,
    error: mocks.error,
    info: mocks.info,
    warning: mocks.warning,
  }),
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

  afterEach(() => {
    vi.useRealTimers();
  });
  const settle = async () => {
    await vi.advanceTimersByTimeAsync(350);
    await flushPromises();
  };
  function settings() {
    vi.useFakeTimers();
    return mount(ProjectDistributionSettings, {
      props: { project: "map" },
      global: { plugins: [setup()], stubs },
    });
  }
  it("loads and validates the version, autosaves edits and switches labels", async () => {
    mocks.status.mockResolvedValue({ ...baseline, version: "1.2.0" });
    const i18n = setup();
    vi.useFakeTimers();
    const wrapper = mount(ProjectDistributionSettings, {props:{project:"map"},global:{plugins:[i18n],stubs}});
    await flushPromises();
    const version = wrapper.get('input[placeholder="1.2.0"]');
    expect((version.element as HTMLInputElement).value).toBe("1.2.0");
    await version.setValue("01.2.3"); await settle();
    expect(version.attributes("aria-invalid")).toBe("true"); expect(mocks.save).not.toHaveBeenCalled();
    await version.setValue("1.3.0-beta.1+build.2"); await settle();
    expect(mocks.save).toHaveBeenCalledWith(expect.objectContaining({ version:"1.3.0-beta.1+build.2" }));
    i18n.global.locale.value="en-US"; await flushPromises(); expect(wrapper.text()).toContain("Mod version");
    wrapper.unmount();
  });
  it("autosaves enabled, directory and artwork together with success feedback and no Save button", async () => {
    const wrapper = settings();
    await flushPromises();
    expect(mocks.save).not.toHaveBeenCalled();
    await wrapper.get("input").setValue("D:/custom/SimCityData");
    await wrapper.get('[role="switch"]').trigger("click");
    const artwork = {
      avatar: "assets/mod/avatar.png",
      gallery: [{ path: "assets/mod/preview.png" }],
    };
    wrapper
      .getComponent(ModPresentationForm)
      .vm.$emit("update:modelValue", artwork);
    await settle();
    expect(mocks.save).toHaveBeenCalledWith({
      version: "0.1.0",
      project: "map",
      revision: "r1",
      enabled: false,
      deploymentDirectory: "D:/custom/SimCityData",
      presentation: artwork,
    });
    expect(mocks.success).toHaveBeenCalledWith(distributionZh.autosaveSaved);
    expect(
      wrapper.findAll("button").some((b) => b.text() === "保存安装设置"),
    ).toBe(false);
    wrapper.unmount();
  });
  it("validates a relative path inline and in Toast, blocks saving it, and accepts empty global-directory fallback", async () => {
    const wrapper = settings();
    await flushPromises();
    await wrapper.get("input").setValue("relative/folder");
    await settle();
    expect(wrapper.get("input").attributes("aria-invalid")).toBe("true");
    expect(mocks.warning).toHaveBeenCalledWith(distributionZh.directoryInvalid);
    expect(mocks.save).not.toHaveBeenCalled();
    await wrapper.get("input").setValue(baseline.deploymentDirectory);
    await flushProjectWrites("map");
    expect(mocks.save).not.toHaveBeenCalled();
    await wrapper.get("input").setValue("");
    await settle();
    expect(mocks.save).toHaveBeenCalledWith(
      expect.objectContaining({ deploymentDirectory: "" }),
    );
    wrapper.unmount();
  });
  it("serializes clearing artwork while a save is pending and flushes the latest edits when Settings closes", async () => {
    let complete!: (value: object) => void;
    mocks.save.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          complete = resolve;
        }),
    );
    const wrapper = settings();
    await flushPromises();
    const artwork = { avatar: "assets/mod/avatar.png", gallery: [] };
    wrapper
      .getComponent(ModPresentationForm)
      .vm.$emit("update:modelValue", artwork);
    await settle();
    wrapper
      .getComponent(ModPresentationForm)
      .vm.$emit("update:modelValue", { avatar: null, gallery: [] });
    await flushPromises();
    wrapper.unmount();
    complete({ ...baseline, revision: "r2", presentation: artwork });
    await flushPromises();
    expect(mocks.save).toHaveBeenNthCalledWith(2, {
      version: "0.1.0",
      project: "map",
      revision: "r2",
      enabled: true,
      deploymentDirectory: baseline.deploymentDirectory,
      presentation: { avatar: null, gallery: [] },
    });
  });
  it("keeps failed edits, shows an error Toast and retries against a refreshed project revision", async () => {
    mocks.save.mockRejectedValueOnce(new Error("project_changed"));
    const wrapper = settings();
    await flushPromises();
    wrapper.getComponent(ModPresentationForm).vm.$emit("update:modelValue", {
      avatar: "assets/mod/a.png",
      gallery: [],
    });
    await settle();
    expect(wrapper.text()).toContain(distributionZh.projectChanged);
    expect(mocks.error).toHaveBeenCalledWith(
      distributionZh.projectChanged,
      expect.anything(),
    );
    mocks.status.mockResolvedValue({ ...baseline, revision: "r3" });
    await wrapper
      .findAll("button")
      .find((b) => b.text() === distributionZh.retrySave)!
      .trigger("click");
    await flushPromises();
    expect(mocks.save).toHaveBeenLastCalledWith(
      expect.objectContaining({
        revision: "r3",
        presentation: { avatar: "assets/mod/a.png", gallery: [] },
      }),
    );
    wrapper.unmount();
  });
  it("keeps test paths optional when packaging saves and switches the portable-target copy", async () => {
    mocks.status.mockResolvedValue({ ...baseline, requiresSaveDirectory: true, saveDirectory: "" });
    const locale = setup();
    const wrapper = mount(ProjectDistributionSettings, {
      props: { project: "map" }, global: { plugins: [locale], stubs },
    });
    await flushPromises();
    expect(wrapper.get("details").attributes("open")).toBeUndefined();
    expect(wrapper.text()).toContain(distributionZh.portableTargetsHint);
    expect(wrapper.text()).not.toContain(distributionZh.saveDirectoryRequired);
    await wrapper.get('input[placeholder="1.2.0"]').setValue("1.2.0");
    await flushProjectWrites("map");
    expect(mocks.save).toHaveBeenCalledWith(expect.objectContaining({ version: "1.2.0" }));
    expect(mocks.warning).not.toHaveBeenCalled();
    locale.global.locale.value = "en-US";
    await flushPromises();
    expect(wrapper.text()).toContain(distributionEn.portableTargetsHint);
    expect(wrapper.get("summary").text()).toBe(distributionEn.localInstallTitle);
    wrapper.unmount();
  });
  it("waits for pending settings before a build can proceed", async () => {
    let complete!: (value: object) => void;
    mocks.save.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          complete = resolve;
        }),
    );
    const wrapper = settings();
    await flushPromises();
    await wrapper.get('[role="switch"]').trigger("click");
    let proceeded = false;
    const waiting = flushProjectWrites("map").then(() => {
      proceeded = true;
    });
    await flushPromises();
    expect(proceeded).toBe(false);
    complete({ ...baseline, enabled: false, revision: "r2" });
    await waiting;
    expect(proceeded).toBe(true);
    wrapper.unmount();
  });
});
