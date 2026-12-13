import { createPinia, setActivePinia } from "pinia";
import { beforeEach, expect, it } from "vitest";
import { useTabStore, type AppTab } from "./tabs";
import { appTabIdentity } from "@/lib/appTabIdentity";
const tab = (fullPath: string, closable = true): AppTab => ({ fullPath, titleKey: "navigation.studioProject", closable });
beforeEach(() => setActivePinia(createPinia()));

it("reuses the project tab at its original position and remembers the last selected view", () => {
  const store = useTabStore();
  store.openTab(tab("/home", false));
  store.openTab(tab("/studio/projects/12"));
  store.openTab(tab("/settings"));
  for (const selected of ["code", "develop", "actions", "settings", "capture"]) {
    store.openTab(tab(`/studio/projects/12?tab=${selected}`));
    expect(store.tabs).toHaveLength(3);
    expect(store.tabs[1]!.fullPath).toBe(`/studio/projects/12?tab=${selected}`);
  }
  expect(store.activeTab?.fullPath).toBe("/studio/projects/12?tab=capture");
});
it("removes pre-existing query-specific duplicates when that project is opened again", () => {
  const store = useTabStore();
  store.tabs = [tab("/home", false), tab("/studio/projects/12?tab=code"), tab("/settings"), tab("/studio/projects/12?tab=actions")];
  store.openTab(tab("/studio/projects/12?tab=develop"));
  expect(store.tabs.map(item => item.fullPath)).toEqual(["/home", "/studio/projects/12?tab=develop", "/settings"]);
});
it("keeps different projects and unrelated query-sensitive pages independent", () => {
  const store = useTabStore();
  for (const path of ["/studio/projects/12?tab=code", "/studio/projects/13?tab=code", "/workspace?file=a", "/workspace?file=b"]) store.openTab(tab(path));
  expect(store.tabs).toHaveLength(4);
  expect(appTabIdentity("/studio/projects/12/?tab=actions#details")).toBe("/studio/projects/12");
  expect(appTabIdentity("/studio/projects/12/assets?tab=actions")).toBe("/studio/projects/12/assets?tab=actions");
});
it("closes the project as a document even when passed an older internal-tab URL", () => {
  const store = useTabStore();
  store.openTab(tab("/home", false)); store.openTab(tab("/studio/projects/12?tab=actions"));
  expect(store.closeTab("/studio/projects/12?tab=code")).toBe("/home");
  expect(store.tabs.map(item => item.fullPath)).toEqual(["/home"]);
  expect(store.activePath).toBe("/home");
});
it.each(["closeLeftTabs", "closeRightTabs", "closeOtherTabs"] as const)("preserves pinned tabs and latest project state when using %s", action => {
  const store = useTabStore();
  store.openTab(tab("/home", false)); store.openTab(tab("/left"));
  store.openTab(tab("/studio/projects/12?tab=settings")); store.openTab(tab("/right"));
  store[action]("/studio/projects/12?tab=code");
  expect(store.tabs.some(item => item.fullPath === "/home")).toBe(true);
  expect(store.activePath).toBe("/studio/projects/12?tab=settings");
  expect(store.activeTab).toBeDefined();
});
it("keeps the active unrelated tab when closing another project and preserves pinned tabs on close all", () => {
  const store = useTabStore();
  store.openTab(tab("/home", false)); store.openTab(tab("/studio/projects/12?tab=code")); store.openTab(tab("/settings"));
  expect(store.closeTab("/studio/projects/12?tab=actions")).toBeUndefined();
  expect(store.activePath).toBe("/settings");
  expect(store.closeAllTabs()).toBe("/home");
});
