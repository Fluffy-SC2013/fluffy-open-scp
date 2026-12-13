import { createPinia } from "pinia";
import { config, flushPromises, shallowMount } from "@vue/test-utils";
import { afterAll, expect, it, vi } from "vitest";
import { tauriApi } from "@/api";
import { i18n } from "@/locales";
import CodeWorkbench from "./CodeWorkbench.vue";
import ModAssetWorkbench from "./asset/ModAssetWorkbench.vue";
const previousStubs = config.global.stubs;
config.global.stubs = { ...previousStubs, DefineProjectActions: false, ProjectActions: false, "ProjectActions.define": false, "ProjectActions.reuse": false };
afterAll(() => { config.global.stubs = previousStubs; });

const camera = vi.hoisted(() => ({ save: vi.fn() }));
const filter = vi.hoisted(() => ({ save: vi.fn() }));
vi.mock("./filters/FilterWorkbench.vue", async () => { const {defineComponent} = await import("vue"); return {default:defineComponent({name:"FilterWorkbench",props:{project:String},setup(_, {expose}){expose({save:filter.save});return()=>null;}})}; });
vi.mock("./camera/CameraWorkbench.vue", async () => { const {defineComponent} = await import("vue"); return {default:defineComponent({name:"CameraWorkbench",inheritAttrs:false,props:{project:String},setup(_, {expose,slots}){expose({save:camera.save});return()=>slots['project-actions']?.();}})}; });

vi.mock("@/api", async (load) => {
  const api = await load<typeof import("@/api")>();
  return {
    ...api,
    isTauri: () => true,
    tauriApi: {
      ...api.tauriApi,
      workspace: { ...api.tauriApi.workspace, codeTree: vi.fn(), codeManifest: vi.fn() },
      buildQueue: { ...api.tauriApi.buildQueue, enqueueProject: vi.fn() },
    },
  };
});
vi.mock("./asset/ModAssetWorkbench.vue", () => ({
  default: { name: "ModAssetWorkbench", props: ["project"] },
}));

it.each([true, false])("routes an asset manifest with engine enabled=%s", async (enabled) => {
  vi.mocked(tauriApi.workspace.codeTree).mockResolvedValue({
    rootPath: "D:/mods/Test asset", fileCount: 1, folderCount: 8, truncated: false, entries: [],
  });
  vi.mocked(tauriApi.workspace.codeManifest).mockResolvedValue({
    existed: true, created: false,
    manifest: {
      format: "openscp.mod", manifest_version: 2, origin: "openscp", mod_type: "assets",
      engine: { enabled, version: 1 },
      ...(enabled ? { workflow: "assets" } : {}),
    },
  });
  const wrapper = shallowMount(CodeWorkbench, {
    props: {
      embedded: true,
      project: {
        id: 1, name: "Test asset", relPath: "Test asset", status: "active",
        folderExists: true, createdAt: 0, updatedAt: 0,
      },
    },
    global: { plugins: [createPinia(), i18n] },
  });
  try {
    await flushPromises();
    expect(wrapper.findComponent(ModAssetWorkbench).exists()).toBe(enabled);
    expect(wrapper.text().includes(i18n.global.t("flow.initialize"))).toBe(!enabled);
    if (enabled) expect(wrapper.getComponent(ModAssetWorkbench).props("project")).toBe("Test asset");
  } finally {
    wrapper.unmount();
  }
});

it.each([undefined,"half-coast","generated","original"])("selects the map editor only for new or current recipe projects (%s)",async(workflow)=>{
  vi.mocked(tauriApi.workspace.codeTree).mockResolvedValue({rootPath:"D:/mods/Map",fileCount:1,folderCount:1,truncated:false,entries:[]});
  vi.mocked(tauriApi.workspace.codeManifest).mockResolvedValue({existed:true,created:false,manifest:{format:"openscp.mod",manifest_version:2,origin:"openscp",mod_type:"map",engine:{enabled:!!workflow,version:1},...(workflow?{workflow}:{})}});
  const wrapper=shallowMount(CodeWorkbench,{props:{embedded:true,project:{id:2,name:"Map",relPath:"Map",status:"active",folderExists:true,createdAt:0,updatedAt:0}},global:{plugins:[createPinia(),i18n]}});
  try {await flushPromises();expect(wrapper.findComponent({name:"MapProjectWorkbench"}).exists()).toBe(!workflow||workflow==="half-coast");}finally{wrapper.unmount()}
});

it("uses the camera editor and stops enqueueing if its save fails",async()=>{
  vi.mocked(tauriApi.workspace.codeTree).mockResolvedValue({rootPath:"D:/mods/Camera",fileCount:1,folderCount:1,truncated:false,entries:[]});
  vi.mocked(tauriApi.workspace.codeManifest).mockResolvedValue({existed:true,created:false,manifest:{format:"openscp.mod",manifest_version:2,origin:"openscp",mod_type:"camera",engine:{enabled:true,version:1}}});
  vi.mocked(tauriApi.buildQueue.enqueueProject).mockResolvedValue({jobId:"camera-build",schema:"schemas/camera/camera.json",logic:null});
  camera.save.mockResolvedValueOnce(false).mockResolvedValueOnce(true);
  const view=shallowMount(CodeWorkbench,{props:{embedded:true,project:{id:3,name:"Camera",relPath:"Camera",folderPath:"D:/mods/Camera",status:"active",folderExists:true,createdAt:0,updatedAt:0}},global:{stubs:{CameraWorkbench:false},plugins:[createPinia(),i18n]}});
  await flushPromises();expect(view.getComponent({name:"CameraWorkbench"}).props('project')).toBe('Camera');
  expect(view.text()).not.toContain(i18n.global.t('flow.buildDeploy'));expect(view.text()).not.toContain(i18n.global.t('flow.initialize'));
  const button=view.findAll('button').find(item=>item.text()===i18n.global.t('flow.build'))!;
  await button.trigger('click');await flushPromises();expect(tauriApi.buildQueue.enqueueProject).not.toHaveBeenCalled();
  await button.trigger('click');await flushPromises();expect(tauriApi.buildQueue.enqueueProject).toHaveBeenCalledWith('D:/mods/Camera','Camera');view.unmount();
});

it("routes picture filters through saved-project Actions and blocks enqueueing after a failed save",async()=>{
  vi.mocked(tauriApi.workspace.codeTree).mockResolvedValue({rootPath:"D:/mods/Filters",fileCount:1,folderCount:1,truncated:false,entries:[]});
  vi.mocked(tauriApi.workspace.codeManifest).mockResolvedValue({existed:true,created:false,manifest:{format:"openscp.mod",manifest_version:2,origin:"openscp",mod_type:"picture_filter",engine:{enabled:true,version:1}}});
  vi.mocked(tauriApi.buildQueue.enqueueProject).mockClear().mockResolvedValue({jobId:"filter-build",schema:"schemas/picture_filter/filters.json",logic:null});
  filter.save.mockResolvedValueOnce(false).mockResolvedValueOnce(true);
  const view=shallowMount(CodeWorkbench,{props:{embedded:true,project:{id:4,name:"Filters",relPath:"Filters",folderPath:"D:/mods/Filters",status:"active",folderExists:true,createdAt:0,updatedAt:0}},global:{stubs:{FilterWorkbench:false},plugins:[createPinia(),i18n]}});
  await flushPromises();expect(view.getComponent({name:"FilterWorkbench"}).props('project')).toBe('Filters');
  const button=view.findAll('button').find(item=>item.text()===i18n.global.t('flow.build'))!;
  await button.trigger('click');await flushPromises();expect(tauriApi.buildQueue.enqueueProject).not.toHaveBeenCalled();
  await button.trigger('click');await flushPromises();expect(tauriApi.buildQueue.enqueueProject).toHaveBeenCalledWith('D:/mods/Filters','Filters');view.unmount();
});
