import { flushPromises, mount } from "@vue/test-utils";
import { createPinia } from "pinia";
import { afterEach, expect, it, vi } from "vitest";
import { command } from "@/api/tauri";
import { i18n } from "@/locales";
import CameraWorkbench from "./CameraWorkbench.vue";
import CameraCurveEditor from "./CameraCurveEditor.vue";
import { cameraFields } from "./cityCamera";
vi.mock("@/api/tauri", () => ({ command: vi.fn() }));
vi.mock("@/composables/useEditorPackages", () => ({useEditorPackages: () => ({opened:[],directory:"",ready:Promise.resolve(),missing:[],failed:false,loading:false})}));
const instance=0x9e5a6813;
function saved(revision="doc-1", distance=[80,100,200]) {
  return { documentRevision:revision,sourcePath:"D:/mods/Camera/assets/camera/source.package",source:{revision:"source-revision",motionStrength:1,profiles:[{instance,curves:cameraFields.map(({hash},index)=>({hash,inherited:false,samples:[[75,100,200],[35],[1],[12000],[14],[80],[270]][index]!}))}]},
    edits:[{instance,hash:cameraFields[0].hash,samples:distance}],motionStrength:0.25 };
}
function editor() {return mount(CameraWorkbench,{props:{project:"Camera"},global:{plugins:[i18n,createPinia()],stubs:{CityCameraPreview:true,EditorPackagesBar:true,FSelect:true}}});}
afterEach(()=>vi.resetAllMocks());
it("restores saved curves/motion and saves the complete draft before reopening",async()=>{
  vi.mocked(command).mockResolvedValueOnce(saved()).mockResolvedValueOnce(saved("doc-2",[90,100,200])).mockResolvedValueOnce(saved("doc-2",[90,100,200]));
  const view=editor();await flushPromises();
  expect(view.getComponent(CameraCurveEditor).props('modelValue')).toBe('80 100 200');
  expect(view.findComponent({name:'CityCameraPreview'}).props('motionStrength')).toBe(0.25);
  view.getComponent(CameraCurveEditor).vm.$emit('update:modelValue','90 100 200');await flushPromises();
  expect(await view.vm.save()).toBe(true);
  expect(command).toHaveBeenLastCalledWith('code_flow',{request:{project:'Camera',action:'camera-project-save',payload:{documentRevision:'doc-1',sourcePath:'D:/mods/Camera/assets/camera/source.package',revision:'source-revision',edits:[{instance,hash:cameraFields[0].hash,samples:[90,100,200]}],motionStrength:0.25}}});
  expect(view.findAll('button').some(button=>button.text()===i18n.global.t('studio.camera.export'))).toBe(false);
  view.unmount();const reopened=editor();await flushPromises();expect(reopened.getComponent(CameraCurveEditor).props('modelValue')).toBe('90 100 200');reopened.unmount();
});
it("does not save after load failure and retains edits when a concurrent save is rejected",async()=>{
  vi.mocked(command).mockRejectedValueOnce(new Error('read failed'));
  const failed=editor();await flushPromises();expect(await failed.vm.save()).toBe(false);expect(command).toHaveBeenCalledTimes(1);failed.unmount();
  vi.mocked(command).mockResolvedValueOnce(saved()).mockRejectedValueOnce({message:'camera_project_changed'});
  const view=editor();await flushPromises();view.getComponent(CameraCurveEditor).vm.$emit('update:modelValue','90 100 200');await flushPromises();expect(await view.vm.save()).toBe(false);expect(view.getComponent(CameraCurveEditor).props('modelValue')).toBe('90 100 200');expect(view.text()).toContain(i18n.global.t('studio.camera.projectChanged'));view.unmount();
});
it("places project actions, resource controls and camera save in one toolbar without changing save behavior",async()=>{
  vi.mocked(command).mockResolvedValueOnce(saved()).mockResolvedValueOnce(saved('doc-2'));
  const view=mount(CameraWorkbench,{props:{project:'Camera'},slots:{'project-actions':'<button class="project-build">Build fixture</button>'},global:{plugins:[i18n,createPinia()],stubs:{CityCameraPreview:true,FSelect:true}}});
  try {
    await flushPromises();
    const toolbar=view.get('.camera-toolbar');
    expect(toolbar.find('.project-build').exists()).toBe(true);
    expect(toolbar.find('.editor-packages-compact').exists()).toBe(true);
    expect(view.get('.page-heading').find('button').exists()).toBe(false);
    const saveButton=toolbar.findAll('button').find(button=>button.text()===i18n.global.t('common.save'))!;
    await saveButton.trigger('click');await flushPromises();
    expect(vi.mocked(command).mock.calls.at(-1)?.[1]).toMatchObject({request:{project:'Camera',action:'camera-project-save'}});
  } finally {view.unmount();}
});
