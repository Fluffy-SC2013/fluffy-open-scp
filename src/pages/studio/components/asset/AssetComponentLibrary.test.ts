import { flushPromises, mount } from "@vue/test-utils";
import { expect, it, vi } from "vitest";
import { i18n } from "@/locales";

import { tauriApi } from "@/api";
import AssetComponentLibrary from "./AssetComponentLibrary.vue";

vi.mock("@/api", () => ({ tauriApi: { packages: { listModelCatalog: vi.fn(), listPropBinCatalog: vi.fn() } } }));

it("requests only the supported prop library and never displays misc or arbitrary referenced models", async () => {
  vi.mocked(tauriApi.packages.listPropBinCatalog).mockResolvedValue([
    ...["trees", "vehicles", "waste", "signs", "misc"].map((category, index) => ({
      resourceId: index, name: `item-${category}`, category,
      model: { typeId: 1, group: 0, instance: index }, modelPackageId: 1,
      modelPackagePath: "Game.package", source: "explicit",
    })),
  ] as Awaited<ReturnType<typeof tauriApi.packages.listPropBinCatalog>>);
  const templateOf = vi.fn();
  const wrapper = mount(AssetComponentLibrary, {
    props: { editEnabled: true, settings:{seed:2076,density:50,trees:12,spacing:5}, propTreeIds: new Set<number>(), templateOf,
      referencedModels: [{ packageId: 1, group: 0, instance: 999, resourceId: 999 }] },
    global: { plugins: [i18n], stubs: { AssetDecalLibrary: true, SpawnerLibraryPanel: true } },
  });
  try {
    await flushPromises();
    expect(tauriApi.packages.listModelCatalog).not.toHaveBeenCalled();
    expect(wrapper.findAll(".library-group")).toHaveLength(4);
    expect(wrapper.findAll(".library-entry").map((entry) => entry.text())).toEqual([
      "item-trees", "item-vehicles", "item-waste", "item-signs",
    ]);
    expect(templateOf).not.toHaveBeenCalled();
    await wrapper.get(".library-entry").trigger("pointerdown");
    expect(wrapper.emitted("place")?.[0]?.[0]).toMatchObject({ packagePath: "Game.package", tgi: { typeId: 1 } });
    expect(templateOf).toHaveBeenCalledExactlyOnceWith(0);
    const initial = i18n.global.locale.value;
    try {
      await wrapper.get('input[type="range"]').setValue("76");
      expect(wrapper.emitted("arrange")?.[0][0]).toMatchObject({density:76});
      i18n.global.locale.value="en-US";
      await flushPromises();
      expect(wrapper.text()).toContain("Cars and trees");
      i18n.global.locale.value="zh-CN";
      await flushPromises();
      expect(wrapper.text()).toContain("车辆与树木");
      const entries = wrapper.findAll(".library-entry");
      await entries[1].trigger("pointerdown");
      await entries[2].trigger("pointerdown");
      expect(wrapper.emitted("place")?.[1][0]).not.toHaveProperty("layout");
      expect(wrapper.emitted("place")?.[2][0]).not.toHaveProperty("layout");
    } finally { i18n.global.locale.value = initial; }
  } finally { wrapper.unmount(); }
});

it("keeps manual lamp dragging and separates placement from tuning", async () => {
  vi.mocked(tauriApi.packages.listPropBinCatalog).mockResolvedValue([]);
  const initial = i18n.global.locale.value;
  i18n.global.locale.value = "zh-CN";
  const view = mount(AssetComponentLibrary, {
    props: { editEnabled:true, settings:{seed:2,density:50,trees:1,spacing:5}, propTreeIds:new Set<number>(),
      templateOf:vi.fn(),referencedModels:[] },
    global:{plugins:[i18n]},
  });
  try {
    await view.findAll(".library-tab").at(-1)!.trigger("click");
    expect(view.text()).toContain("自动布灯");
    expect(view.text()).toContain("点光源");
    const buttons = view.findAll(".light-actions button");
    expect(buttons[1].attributes("disabled")).toBeDefined();
    await buttons[0].trigger("click");
    await view.findAll(".library-entry")[1].trigger("pointerdown");
    expect(view.emitted("place")?.[0][0]).toMatchObject({kind:"light",lightType:"Spot"});
    await view.setProps({selectedUnitId:"light:2",units:[{kind:"light",index:2} as import("@/api/tauri").LightUnit]});
    await buttons[1].trigger("click");
    await view.get(".light-actions > button").trigger("click");
    expect(view.emitted("lights")).toEqual([["add"],["tune"],["selected"]]);
    i18n.global.locale.value="en-US";
    await flushPromises();
    expect(view.text()).toContain("Tune selected light only");
    expect(view.text()).toContain("Spotlights");
    await view.setProps({lightsBusy:true});
    expect(view.findAll(".light-actions button").every(b=>b.attributes("disabled")!==undefined)).toBe(true);
  } finally {view.unmount();i18n.global.locale.value=initial}
});
