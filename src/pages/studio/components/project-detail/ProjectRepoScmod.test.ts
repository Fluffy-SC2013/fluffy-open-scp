import { createPinia } from "pinia";
import { shallowMount, flushPromises } from "@vue/test-utils";
import { expect, it, vi } from "vitest";
import { tauriApi } from "@/api";
import { i18n } from "@/locales";
import ProjectRepoCodeTab from "./ProjectRepoCodeTab.vue";
vi.mock("@/api", async () => {
  const actual = await vi.importActual<typeof import("@/api")>("@/api");
  return { ...actual, isTauri: () => true };
});
it("lists and reveals SCMOD releases using their actual artifact paths", async () => {
  const relativePath = ".build/releases/OpenSCP_abcdef.scmod";
  vi.spyOn(tauriApi.studio.projects, "repoSummary").mockResolvedValue({
    author: "",
    version: "1.0.0",
    modType: "map",
    description: "",
    languages: [],
    languageTruncated: false,
    totalSourceBytes: 0,
    releases: [
      {
        name: "OpenSCP_abcdef.scmod",
        relativePath,
        buildHash: "abcdef",
        size: 1234,
        modifiedMs: Date.now(),
        format: "scmod",
      },
      { name: "map-runtime.exe", relativePath: ".build/runtime/map-runtime.exe", buildHash: "runtime", size: 5678, modifiedMs: Date.now(), format: "exe" },
    ],
  });
  vi.spyOn(tauriApi.workspace, "codeReadText").mockRejectedValue(
    new Error("missing"),
  );
  vi.spyOn(tauriApi.workspace, "codeOpenInExplorer").mockResolvedValue(
    undefined,
  );
  const locale = i18n.global.locale.value;
  i18n.global.locale.value = "en-US";
  const wrapper = shallowMount(ProjectRepoCodeTab, {
    props: {
      project: {
        id: 2,
        name: "Map",
        relPath: "map-test",
        status: "active",
        folderExists: true,
        createdAt: 0,
        updatedAt: 0,
      },
      groupName: "",
    },
    global: { plugins: [createPinia(), i18n] },
  });
  try {
    await flushPromises();
    expect(wrapper.get(".release-list").text()).toContain("SCMOD archive");
    expect(wrapper.get(".release-list").text()).toContain("Game executable");
    i18n.global.locale.value = "zh-CN";
    await flushPromises();
    expect(wrapper.get(".release-list").text()).toContain("游戏运行程序");
    await wrapper.get("button.release-package").trigger("click");
    expect(tauriApi.workspace.codeOpenInExplorer).toHaveBeenCalledWith(
      "map-test",
      relativePath,
    );
  } finally {
    wrapper.unmount();
    i18n.global.locale.value = locale;
    vi.restoreAllMocks();
  }
});
