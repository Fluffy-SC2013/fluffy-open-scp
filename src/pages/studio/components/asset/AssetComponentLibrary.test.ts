import { flushPromises, mount } from "@vue/test-utils";
import { expect, it, vi } from "vitest";
import { i18n } from "@/locales";
import FSelect from "@/components/ui/FSelect.vue";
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
    props: { editEnabled: true, propTreeIds: new Set<number>(), templateOf,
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
      wrapper.getComponent(FSelect).vm.$emit("update:modelValue","rowX");
      i18n.global.locale.value="en-US";
      await flushPromises();
      expect(wrapper.text()).toContain("Vehicle and tree layout");
      i18n.global.locale.value="zh-CN";
      await flushPromises();
      expect(wrapper.text()).toContain("车辆与树木布局");
      const entries = wrapper.findAll(".library-entry");
      await entries[1].trigger("pointerdown");
      await entries[2].trigger("pointerdown");
      expect(wrapper.emitted("place")?.[1][0]).toMatchObject({
        layout:{category:"vehicles", pattern:"rowX", seed:2076, variants:[{resourceId:1}]},
      });
      expect(wrapper.emitted("place")?.[2][0]).not.toHaveProperty("layout");
    } finally { i18n.global.locale.value = initial; }
  } finally { wrapper.unmount(); }
});
