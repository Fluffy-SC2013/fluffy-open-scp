import { flushPromises, mount } from "@vue/test-utils";
import { afterEach, expect, it, vi } from "vitest";
import { i18n } from "@/locales";
import Setup from "./SimCityDataSetup.vue";
const api = vi.hoisted(() => ({ get: vi.fn(), set: vi.fn(), detect: vi.fn(), pick: vi.fn() }));
vi.mock("@/api", () => ({ isTauri: () => true, tauriApi: {
  settings: { get: api.get, setGameDirectory: api.set, detectGameDirectory: api.detect }, workspace: { pickDirectory: api.pick },
} }));
const candidate = (path: string) => ({ path, exists: true, isDirectory: true, accessible: true, hasPackageMarker: true });
const settings = (path: string) => ({ gameDataPath: path, gameDirectory: candidate(path) });
const views: ReturnType<typeof mount>[] = [];
function setup() {
  const view = mount(Setup, { global: { plugins: [i18n] } });
  views.push(view);
  return view;
}
afterEach(() => { views.splice(0).forEach(view => view.unmount()); vi.resetAllMocks(); i18n.global.locale.value = "zh-CN"; });
it("discovers multiple usable instances without saving either, then saves only the chosen native-normalized path", async () => {
  api.get.mockResolvedValue({});
  api.detect.mockResolvedValue({ candidates: [candidate("D:/First/SimCityData"), candidate("D:/Second/SimCityData"), { ...candidate("D:/Bad"), hasPackageMarker: false }] });
  api.set.mockResolvedValue(settings("D:/Second/SimCityData"));
  const view = setup(); await flushPromises();
  expect(api.set).not.toHaveBeenCalled();
  expect(view.findAll(".candidates li")).toHaveLength(2);
  await view.findAll(".candidates button")[1]!.trigger("click"); await flushPromises();
  expect(api.set).toHaveBeenCalledWith("D:/Second/SimCityData");
  expect(view.get(".path").text()).toBe("D:/Second/SimCityData");
  expect(view.emitted("saved")).toHaveLength(1);
  i18n.global.locale.value = "en-US"; await flushPromises();
  expect(view.text()).toContain("Current SimCityData");
  expect(view.text()).toContain("save Games folder");
});
it("keeps the valid current instance if selecting another directory fails", async () => {
  api.get.mockResolvedValue(settings("D:/Current/SimCityData")); api.detect.mockResolvedValue({ candidates: [] });
  api.pick.mockResolvedValue("D:/Game/SimCityUserData");
  api.set.mockRejectedValue({ code: "simcity_data_required", message: "directories.invalidData" });
  const view = setup(); await flushPromises();
  await view.get(".alternatives button").trigger("click"); await flushPromises();
  expect(view.get(".path").text()).toBe("D:/Current/SimCityData");
  expect(view.get('[role="alert"]').text()).toContain("不能用作游戏资源来源");
  expect(view.emitted("saved")).toBeUndefined();
});
it("lets manual selection succeed when discovery fails and catches picker errors", async () => {
  api.get.mockResolvedValue({}); api.detect.mockRejectedValue(new Error("scan failure"));
  api.pick.mockRejectedValue(new Error("picker failure"));
  const view = setup(); await flushPromises();
  expect(view.text()).toContain("自动查找未完成");
  await view.get(".pick").trigger("click"); await flushPromises();
  expect(view.get('[role="alert"]').text()).toContain("picker failure");
  api.set.mockResolvedValue(settings("D:/Manual/SimCityData"));
  await view.get("input").setValue("D:/Manual/SimCityData"); await view.get("form").trigger("submit"); await flushPromises();
  expect(view.get(".path").text()).toBe("D:/Manual/SimCityData");
});
it("locks selections until the picker closes and preserves the current instance on cancel", async () => {
  api.get.mockResolvedValue(settings("D:/Current/SimCityData")); api.detect.mockResolvedValue({ candidates: [] });
  let finish!: (value: null) => void;
  api.pick.mockReturnValue(new Promise(resolve => { finish = resolve; }));
  const view = setup(); await flushPromises();
  await view.get(".alternatives button").trigger("click");
  expect(view.get(".alternatives button").attributes("disabled")).toBeDefined();
  finish(null); await flushPromises();
  expect(view.get(".path").text()).toBe("D:/Current/SimCityData");
  expect(api.set).not.toHaveBeenCalled();
});
