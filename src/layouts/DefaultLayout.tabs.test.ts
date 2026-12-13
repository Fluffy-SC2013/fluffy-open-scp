import { createPinia } from "pinia";
import { defineComponent, h, onMounted, onUnmounted } from "vue";
import { createMemoryHistory, createRouter, useRoute } from "vue-router";
import { flushPromises, mount } from "@vue/test-utils";
import { expect, it, vi } from "vitest";
import { i18n } from "@/locales";
import { useTabStore } from "@/stores/tabs";
import DefaultLayout from "./DefaultLayout.vue";
import TabBar from "@/components/layout/TabBar.vue";
vi.mock("@/router/registry", () => ({ leafNavigationItems: [], navigationGroups: [], topLevelNavigationItems: [] }));

it("keeps one shell tab and one project page instance across internal navigation, while reload still remounts", async () => {
  let mounts = 0, unmounts = 0;
  const ProjectProbe = defineComponent({ name: "ProjectProbe", setup() {
    const route = useRoute(); onMounted(() => mounts++); onUnmounted(() => unmounts++);
    return () => h("div", { class: "project-probe" }, route.fullPath);
  } });
  const router = createRouter({ history: createMemoryHistory(), routes: [
    { path: "/studio/projects/:id", component: ProjectProbe, meta: { titleKey: "navigation.studioProject" } },
    { path: "/home", component: { render: () => h("div") }, meta: { titleKey: "navigation.home" } },
  ] });
  await router.push("/studio/projects/12"); await router.isReady();
  const pinia = createPinia(); const store = useTabStore(pinia);
  const view = mount(DefaultLayout, { global: {
    plugins: [pinia, router, i18n],
    stubs: {
      Navbar: true, WindowTitlebar: true, SidebarNav: true, CommandPalette: true,
      ChatAssistantDock: true, SettingsPanel: true, SetupGuardDialog: true, FSheet: true,
    },
  } });
  try {
    await flushPromises();
    const firstTabElement = view.get(".tab-bar [role=tab]").element;
    for (const selected of ["develop", "actions", "settings", "code"]) {
      await router.replace(`/studio/projects/12?tab=${selected}`); await flushPromises();
      expect(view.findAll(".tab-bar [role=tab]")).toHaveLength(1);
      expect(view.get(".tab-bar [role=tab]").attributes("aria-selected")).toBe("true");
      expect(view.get(".tab-bar [role=tab]").element).toBe(firstTabElement);
      expect(view.get(".project-probe").text()).toContain(`tab=${selected}`);
      expect(mounts).toBe(1); expect(unmounts).toBe(0);
    }
    view.getComponent(TabBar).vm.$emit("reload", router.currentRoute.value.fullPath); await flushPromises();
    expect(mounts).toBe(2); expect(unmounts).toBe(1);
    await router.push("/studio/projects/13"); await flushPromises();
    expect(store.tabs).toHaveLength(2); expect(mounts).toBe(3);
    await view.findAll(".tab-bar [role=tab]")[0]!.trigger("click"); await flushPromises();
    expect(router.currentRoute.value.fullPath).toBe("/studio/projects/12?tab=code");
    view.getComponent(TabBar).vm.$emit("closeCurrent", router.currentRoute.value.fullPath); await flushPromises();
    expect(store.tabs).toHaveLength(1); expect(router.currentRoute.value.path).toBe("/studio/projects/13");
  } finally { view.unmount(); }
});
