import { flushPromises, mount } from "@vue/test-utils";
import { afterEach, expect, it, vi } from "vitest";
import { i18n } from "@/locales";
import Form from "./ProjectFormSheet.vue";
import FSelect from "@/components/ui/FSelect.vue";
import { projectTasks } from "./project-creation/projectTasks";
const views: ReturnType<typeof mount>[] = [];
function setup(props = {}) {
  const view = mount(Form, { props: { open: true, groups: [], ...props }, global: { plugins: [i18n], stubs: { FSheet: { template: "<div><slot /></div>" } } } });
  views.push(view); return view;
}
afterEach(() => { views.splice(0).forEach(view => view.unmount()); i18n.global.locale.value = "zh-CN"; });
it("requires an intentional task choice, retains all nine types, and keeps filter metadata optional", async () => {
  const view = setup();
  expect(view.getComponent(FSelect).props("modelValue")).toBe("");
  expect(view.getComponent(FSelect).props("options").map((value: { value: string }) => value.value)).toEqual(["", ...projectTasks]);
  await view.get("input").setValue("My filter");
  await view.get("form").trigger("submit");
  expect(view.emitted("create")).toBeUndefined();
  view.getComponent(FSelect).vm.$emit("update:modelValue", "picture_filter");
  await flushPromises();
  expect(view.findAll("input")[1]!.attributes("required")).toBeUndefined();
  await view.get("form").trigger("submit");
  expect(view.emitted("create")?.[0]).toEqual(["My filter", undefined, undefined, "", "picture_filter"]);
});
it("explains map limits and expert-project limitations before creation and updates languages", async () => {
  const view = setup();
  view.getComponent(FSelect).vm.$emit("update:modelValue", "map"); await flushPromises();
  expect(view.text()).toContain("8192×8192"); expect(view.text()).toContain("不保证官方 EXE 可载入");
  i18n.global.locale.value = "en-US"; await flushPromises(); expect(view.text()).toContain("expanded runtime");
  view.getComponent(FSelect).vm.$emit("update:modelValue", "code"); await flushPromises();
  expect(view.text()).toContain("without a complete dedicated visual editor");
});
it("retains entered content after a failed real save and closes only after a successful retry", async () => {
  const save = vi.fn().mockRejectedValueOnce(new Error("Folder is busy")).mockResolvedValueOnce(undefined);
  const view = setup({ submitProject: save });
  view.getComponent(FSelect).vm.$emit("update:modelValue", "assets");
  await view.get("input").setValue("Keep my work");
  await view.findAll("input")[1]!.setValue("Builder");
  expect(view.get("button.primary").attributes("disabled")).toBeDefined();
  await view.get("textarea").setValue("Building");
  await view.get("form").trigger("submit"); await flushPromises();
  expect(view.get('[role="alert"]').text()).toContain("Folder is busy");
  expect(view.emitted("update:open")).toBeUndefined();
  expect((view.get("input").element as HTMLInputElement).value).toBe("Keep my work");
  await view.get("form").trigger("submit"); await flushPromises();
  expect(save).toHaveBeenCalledTimes(2); expect(view.emitted("create")).toBeUndefined();
  expect(view.emitted("update:open")?.at(-1)).toEqual([false]);
});
it("preserves editing metadata without selecting or changing an existing project type", async () => {
  const save = vi.fn().mockResolvedValue(undefined);
  const project = { id: 8, name: "Existing", relPath: "Existing", description: "Keep", groupId: 2, status: "released", folderExists: true, createdAt: 0, updatedAt: 0 };
  const view = setup({ project, submitProject: save });
  expect(view.findComponent(FSelect).exists()).toBe(false);
  await view.get("form").trigger("submit"); await flushPromises();
  expect(save).toHaveBeenCalledWith(expect.objectContaining({ name: "Existing", groupId: 2, description: "Keep", status: "released", modType: undefined }));
});

it("shows the required map author outside any accordion and keeps the description optional", async () => {
  const view = setup();
  view.getComponent(FSelect).vm.$emit("update:modelValue", "map");
  await view.get("input").setValue("Coast");
  const author = view.findAll("input")[1]!;
  expect(author.element.closest("details")).toBeNull();
  expect(author.attributes("required")).toBeDefined();
  expect(view.get("textarea").attributes("required")).toBeUndefined();
  await author.setValue("   ");
  await view.get("form").trigger("submit");
  expect(view.emitted("create")).toBeUndefined();
  expect(view.text()).not.toContain("16384");
  await author.setValue(" Player ");
  await view.get("form").trigger("submit");
  expect(view.emitted("create")?.[0]).toEqual(["Coast", undefined, undefined, "Player", "map"]);
});
