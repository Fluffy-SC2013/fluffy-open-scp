import { mount, flushPromises } from "@vue/test-utils";
import { createI18n } from "vue-i18n";
import { describe, expect, it, vi, beforeEach } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import ModPresentationForm from "./ModPresentationForm.vue";
import { distributionZh, distributionEn } from "@/locales/distribution";
import type { ModPresentation } from "@/api/distribution";
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));
function setup(model: ModPresentation = { avatar: null, gallery: [] }) {
  const i18n = createI18n({
    legacy: false,
    locale: "zh-CN",
    messages: {
      "zh-CN": { distribution: distributionZh },
      "en-US": { distribution: distributionEn },
    },
  });
  const wrapper = mount(ModPresentationForm, {
    props: {
      project: "project",
      modelValue: model,
      disabled: false,
      "onUpdate:modelValue": (value: ModPresentation) => {
        void wrapper.setProps({ modelValue: value });
      },
    },
    global: { plugins: [i18n] },
  });
  return { wrapper, i18n };
}
describe("Mod presentation uploads", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.mocked(invoke).mockImplementation(async (_command, args) => {
      const { action, payload } = (
        args as {
          request: {
            action: string;
            payload: { path?: string; asset?: string };
          };
        }
      ).request;
      return action === "import-mod-image"
        ? { asset: `assets/mod/${payload.path}.png` }
        : { data: "data:image/png;base64,AQ==" };
    });
  });
  it("uploads avatar and gallery, previews, captions, orders and removes without mutating props", async () => {
    const { wrapper, i18n } = setup();
    vi.mocked(open).mockResolvedValueOnce("avatar");
    await wrapper
      .findAll("button")
      .find((b) => b.text() === "上传图标")!
      .trigger("click");
    await flushPromises();
    expect(wrapper.props("modelValue").avatar).toBe("assets/mod/avatar.png");
    expect(wrapper.get("img.avatar").attributes("src")).toContain(
      "data:image/png",
    );
    vi.mocked(open).mockResolvedValueOnce(["first", "second"]);
    await wrapper
      .findAll("button")
      .find((b) => b.text() === "添加图库图片")!
      .trigger("click");
    await flushPromises();
    expect(wrapper.findAll(".gallery-stage img")).toHaveLength(1);
    expect(wrapper.findAll(".gallery-thumbnails button")).toHaveLength(2);
    await wrapper.findAll(".gallery input")[1]!.setValue("English caption");
    await wrapper.get('[aria-label="向后移动图片 1"]').trigger("click");
    await flushPromises();
    expect(wrapper.props("modelValue").gallery[1]?.caption?.["en-US"]).toBe(
      "English caption",
    );
    i18n.global.locale.value = "en-US";
    await flushPromises();
    expect(wrapper.text()).toContain("Upload avatar");
    await wrapper.get('[aria-label="Show image 1"]').trigger("click");
    await wrapper.get('[aria-label="Remove image 1"]').trigger("click");
    expect(wrapper.props("modelValue").gallery).toHaveLength(1);
    await wrapper
      .findAll("button")
      .find((b) => b.text() === "Remove avatar")!
      .trigger("click");
    expect(wrapper.props("modelValue").avatar).toBeNull();
    wrapper.unmount();
  });
  it("keeps authored images after cancellation or invalid input and ignores uploads for another project", async () => {
    const { wrapper } = setup();
    vi.mocked(open).mockResolvedValueOnce(null);
    await wrapper.findAll("button")[0]!.trigger("click");
    await flushPromises();
    expect(invoke).not.toHaveBeenCalled();
    vi.mocked(open).mockResolvedValueOnce("bad");
    vi.mocked(invoke).mockRejectedValueOnce(new Error("invalid"));
    await wrapper.findAll("button")[0]!.trigger("click");
    await flushPromises();
    expect(wrapper.get('[role="alert"]').text()).toContain("无法导入");
    expect(wrapper.props("modelValue").avatar).toBeNull();
    let resolve!: (value: string) => void;
    vi.mocked(open).mockImplementationOnce(
      () =>
        new Promise((r) => {
          resolve = r;
        }),
    );
    await wrapper.findAll("button")[0]!.trigger("click");
    await wrapper.setProps({ project: "another" });
    resolve("old");
    await flushPromises();
    expect(wrapper.props("modelValue").avatar).toBeNull();
    wrapper.unmount();
  });
});
