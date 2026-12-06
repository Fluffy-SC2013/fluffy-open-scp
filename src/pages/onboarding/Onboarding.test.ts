import { flushPromises, mount } from "@vue/test-utils";
import { afterEach, expect, it, vi } from "vitest";
import { i18n } from "@/locales";
import Onboarding from "./index.vue";
const api=vi.hoisted(()=>({get:vi.fn(),set:vi.fn(),pick:vi.fn(),detect:vi.fn(),complete:vi.fn()}));
vi.mock("vue-router",()=>({useRouter:()=>({replace:vi.fn()})}));
vi.mock("@/api",()=>({isTauri:()=>true,tauriApi:{settings:{get:api.get,setGameDirectory:api.set,detectGameDirectory:api.detect},workspace:{pickDirectory:api.pick},studio:{completeOnboarding:api.complete}}}));
afterEach(()=>{vi.resetAllMocks();i18n.global.locale.value="zh-CN";});
it("names SimCityData and displays the normalized data folder after a root selection",async()=>{
  api.get.mockResolvedValue({});api.detect.mockResolvedValue({candidates:[]});
  api.pick.mockResolvedValue("D:/Game");api.set.mockResolvedValue({gameDataPath:"D:/Game/SimCityData"});
  const page=mount(Onboarding,{global:{plugins:[i18n]}});await flushPromises();
  expect(page.text()).toContain("选择 SimCityData 文件夹");expect(page.text()).toContain("SimCityUserData");
  await page.get(".pick").trigger("click");await flushPromises();
  expect(api.pick).toHaveBeenCalledWith("选择 SimCityData 文件夹（游戏资源）");
  expect(page.get(".path").text()).toBe("D:/Game/SimCityData");
  i18n.global.locale.value="en-US";await flushPromises();expect(page.text()).toContain("SimCityData folder");
  page.unmount();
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
