import { flushPromises, mount } from "@vue/test-utils";
import { afterEach, expect, it, vi } from "vitest";
import { i18n } from "@/locales";
import Onboarding from "./index.vue";
const api=vi.hoisted(()=>({get:vi.fn(),set:vi.fn(),pick:vi.fn(),detect:vi.fn(),complete:vi.fn(),replace:vi.fn()}));
vi.mock("vue-router",()=>({useRouter:()=>({replace:api.replace})}));
vi.mock("@/api",()=>({isTauri:()=>true,tauriApi:{settings:{get:api.get,setGameDirectory:api.set,detectGameDirectory:api.detect},workspace:{pickDirectory:api.pick},studio:{completeOnboarding:api.complete}}}));
afterEach(()=>{vi.resetAllMocks();i18n.global.locale.value="zh-CN";});
it("names SimCityData and displays the normalized data folder after a root selection",async()=>{
  api.get.mockResolvedValue({});api.detect.mockResolvedValue({candidates:[]});
  api.pick.mockResolvedValue("D:/Game");api.set.mockResolvedValue({gameDataPath:"D:/Game/SimCityData",gameDirectory:{path:"D:/Game/SimCityData",isDirectory:true,accessible:true,hasPackageMarker:true}});
  const page=mount(Onboarding,{global:{plugins:[i18n]}});await flushPromises();
  expect(page.text()).toContain("SimCityData 文件夹（游戏资源）");expect(page.text()).toContain("SimCityUserData");
  await page.get(".pick").trigger("click");await flushPromises();
  expect(api.pick).toHaveBeenCalledWith("选择 SimCityData 文件夹（游戏资源）");
  expect(page.get(".path").text()).toBe("D:/Game/SimCityData");expect(page.get('.primary').text()).toBe('开始使用');
  i18n.global.locale.value="en-US";await flushPromises();expect(page.text()).toContain("SimCityData folder");
  page.unmount();
});
it("keeps onboarding open if completion fails and permits an explicit later-setup path",async()=>{
  api.get.mockResolvedValue({});api.detect.mockResolvedValue({candidates:[]});api.complete.mockRejectedValueOnce(new Error('write failed')).mockResolvedValueOnce({});
  const page=mount(Onboarding,{global:{plugins:[i18n]}});await flushPromises();
  expect(page.get('.primary').text()).toBe('稍后配置，先进入应用');
  await page.get('.primary').trigger('click');await flushPromises();
  expect(api.replace).not.toHaveBeenCalled();expect(page.get('[role="alert"]').text()).toContain('write failed');
  await page.get('.primary').trigger('click');await flushPromises();expect(api.replace).toHaveBeenCalledWith('/');page.unmount();
});
it("rejects a save folder with an actionable explanation",async()=>{
  api.get.mockResolvedValue({});api.detect.mockResolvedValue({candidates:[]});api.pick.mockResolvedValue("D:/Game/SimCityUserData");
  api.set.mockRejectedValue({code:"simcity_data_required",message:"directories.invalidData"});
  const page=mount(Onboarding,{global:{plugins:[i18n]}});await flushPromises();
  await page.get(".pick").trigger("click");await flushPromises();
  expect(page.text()).toContain("不能用作游戏资源来源");expect(page.find(".ok-flag").exists()).toBe(false);
  i18n.global.locale.value="en-US";await flushPromises();expect(page.text()).toContain("cannot be used as the game resource source");
  page.unmount();
});
