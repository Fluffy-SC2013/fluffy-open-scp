import { mount, flushPromises } from "@vue/test-utils";
import { beforeEach, expect, it, vi } from "vitest";
import { i18n } from "@/locales";
import ProjectRepoSettingsTab from "./ProjectRepoSettingsTab.vue";
import { projectNameError } from "../distribution/settingsValidation";
const mocks = vi.hoisted(() => ({
  update: vi.fn(),
  success: vi.fn(),
  error: vi.fn(),
  info: vi.fn(),
  warning: vi.fn(),
}));
vi.mock("@/stores/modProjects", () => ({
  useModProjectsStore: () => ({ updateProject: mocks.update }),
}));
vi.mock("@/composables/useToast", () => ({ useToast: () => mocks }));
const project = {
  id: 1,
  name: "Original",
  relPath: "Original",
  status: "active" as const,
  description: "",
  folderExists: true,
  createdAt: 0,
  updatedAt: 0,
};
beforeEach(() => {
  vi.clearAllMocks();
  i18n.global.locale.value = "zh-CN";
});
function setup() {
  return mount(ProjectRepoSettingsTab, {
    props: { project, groups: [] },
    global: {
      plugins: [i18n],
      stubs: {
        FIcon: true,
        ProjectDistributionSettings: true,
        FSelect: true,
        FDropdown: { template: '<div><slot name="trigger" /></div>' },
      },
    },
  });
}
it("validates required names, identifies unsaved changes, reports failures and only confirms a successful save", async () => {
  const wrapper = setup();
  expect(wrapper.get(".settings-page").element.firstElementChild?.tagName.toLowerCase()).toBe("project-distribution-settings-stub");
  const save = () =>
    wrapper.findAll("button").find((b) => b.text() === "保存项目设置")!;
  expect(save().attributes("disabled")).toBeDefined();
  await wrapper.get("input").setValue("");
  await wrapper.get("input").trigger("blur");
  expect(mocks.warning).toHaveBeenCalledWith("请填写项目名称。");
  expect(save().attributes("disabled")).toBeDefined();
  await wrapper.get("input").setValue("bad/name");
  expect(wrapper.get("input").attributes("aria-invalid")).toBe("true");
  expect(mocks.update).not.toHaveBeenCalled();
  await wrapper.get("input").setValue("Changed");
  expect(mocks.info).toHaveBeenCalled();
  mocks.update.mockRejectedValueOnce(new Error("directory busy"));
  await save().trigger("click");
  await flushPromises();
  expect(mocks.error).toHaveBeenCalled();
  expect((wrapper.get("input").element as HTMLInputElement).value).toBe(
    "Changed",
  );
  expect(mocks.success).not.toHaveBeenCalled();
  mocks.update.mockResolvedValueOnce(undefined);
  await save().trigger("click");
  await flushPromises();
  expect(mocks.success).toHaveBeenCalledWith("项目设置已保存");
  expect(save().attributes("disabled")).toBeDefined();
  wrapper.unmount();
});
it("warns when leaving unsaved project edits and mirrors UTF-8 backend name limits", async () => {
  const wrapper = setup();
  await wrapper.get("input").setValue("Pending");
  wrapper.unmount();
  expect(mocks.warning).toHaveBeenCalledWith("有未保存的更改。");
  expect(projectNameError("中".repeat(26))).toBe("");
  expect(projectNameError("中".repeat(27))).toBe("distribution.nameTooLong");
  expect(projectNameError(".hidden")).toBe("distribution.nameInvalid");
});
