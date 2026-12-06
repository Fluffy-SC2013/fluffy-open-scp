import { createPinia } from "pinia";
import { flushPromises, shallowMount } from "@vue/test-utils";
import { expect, it, vi } from "vitest";
import { i18n } from "@/locales";
import { useModProjectsStore } from "@/stores/modProjects";
import StudioPage from "./index.vue";
import ProjectFormSheet from "./components/ProjectFormSheet.vue";
import ProjectTaskPicker from "./components/project-creation/ProjectTaskPicker.vue";
vi.mock("@/api", async load => ({ ...(await load<typeof import("@/api")>()), isTauri: () => true }));

it("waits for the actual project-store create promise and preserves the form after a failure", async () => {
  const pinia = createPinia();
  const store = useModProjectsStore(pinia);
  vi.spyOn(store, "loadAll").mockResolvedValue();
  const create = vi.spyOn(store, "createProject").mockRejectedValueOnce(new Error("existing folder" )).mockResolvedValueOnce(undefined);
  store.devRoot = "mods";
  const view = shallowMount(StudioPage, { global: {
    plugins: [pinia, i18n],
    stubs: { RouterLink: true, ProjectFormSheet: false, FSheet: { template: '<div v-if="open"><slot /></div>', props: ["open"] } },
  } });
  try {
    await view.get(".toolbar-button.primary").trigger("click");
    const form = view.getComponent(ProjectFormSheet);
    form.getComponent(ProjectTaskPicker).vm.$emit("update:modelValue", "camera");
    await form.get("input").setValue("My camera");
    await form.get("form").trigger("submit"); await flushPromises();
    expect(create).toHaveBeenCalledWith("My camera", undefined, undefined, "", "camera");
    expect(form.props("open")).toBe(true);
    expect(form.get('[role="alert"]').text()).toContain("existing folder");
    await form.get("form").trigger("submit"); await flushPromises();
    expect(create).toHaveBeenCalledTimes(2);
    expect(form.props("open")).toBe(false);
  } finally { view.unmount(); }
});
