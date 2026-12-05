import { flushPromises, shallowMount } from "@vue/test-utils";
import { expect, it, vi } from "vitest";
import { i18n } from "@/locales";
import Detail from "./detail.vue";
const state=vi.hoisted(()=>({kind:"camera",query:{tab:"capture"},replace:vi.fn(),project:{id:1,name:"Camera",relPath:"Camera",folderPath:"D:/mods/Camera",folderExists:true,status:"active",createdAt:0,updatedAt:0}}));
vi.mock("vue-router",()=>({useRoute:()=>({params:{id:"1"},query:state.query}),useRouter:()=>({replace:state.replace,push:vi.fn()})}));
vi.mock("@/api",()=>({isTauri:()=>true,tauriApi:{workspace:{codeReadText:vi.fn(async()=>({content:JSON.stringify({mod_type:state.kind})})),vanillaVariantPowerFields:vi.fn(async()=>({}))}}}));
vi.mock("@/stores/modProjects",()=>({useModProjectsStore:()=>({projects:[state.project],groups:[],groupName:()=>"",loadAll:vi.fn(),deleteProject:vi.fn()})}));
it.each(['camera','picture_filter','road','assets','map_resources'])("applies capture capability and deep-link fallback for %s",async kind=>{
  state.kind=kind;state.query={tab:'capture'};
  const view=shallowMount(Detail,{global:{plugins:[i18n],stubs:{RouterLink:true}}});await flushPromises();
  const labels=view.findAll('[role="tab"]').map(tab=>tab.text());const hidden=kind==='camera'||kind==='picture_filter'||kind==='road';
  expect(labels.includes(i18n.global.t('assetCapture.title'))).toBe(!hidden);
  expect(view.findComponent({name:'ProjectAssetCaptureTab'}).exists()).toBe(kind==='assets');
  if(hidden)expect(view.findComponent({name:'ProjectRepoCodeTab'}).exists()).toBe(true);
  const actions=view.findAll('[role="tab"]').find(tab=>tab.text()===i18n.global.t('studio.repo.tabActions'))!;
  await actions.trigger('click');await flushPromises();expect(view.getComponent({name:'BuildActionsPanel'}).props('camera')).toBe(kind==='camera');view.unmount();
});
