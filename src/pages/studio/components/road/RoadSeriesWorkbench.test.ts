import { mount, flushPromises } from "@vue/test-utils";
import { expect, it, vi } from "vitest";
import { tauriApi } from "@/api";
import { command } from "@/api/tauri";
import { i18n } from "@/locales";
import Workbench from "./RoadSeriesWorkbench.vue";
import type { RoadSeries } from "./roadSeries";
vi.mock("@/api", () => ({
  tauriApi: { workspace: { pickImageFile: vi.fn() } },
}));
vi.mock("@/api/tauri", async (orig) => ({
  ...(await orig<typeof import("@/api/tauri")>()),
  command: vi.fn(),
}));

it("creates a density, returns to cards, edits only on demand, then offers SCMod packaging", async () => {
  let schema: RoadSeries = {
    format: "openscp.road-series/2",
    template: {
      format: "openscp.road-asset/1",
      title: "Canal",
      identity: 1,
      description: "",
      recipe: "lowStreet",
      gamePackage: "game",
      scriptsPackage: "scripts",
    },
    assets: [],
  };
  vi.mocked(command).mockImplementation(async (_, args) => {
    const request = (
      args as {
        request: {
          action: string;
          payload?: { schema: RoadSeries; path?: string };
        };
      }
    ).request;
    if (request.action === "read-menu-image") return { data: null };
    if (request.action === "import-menu-image")
      return { asset: request.payload!.path };
    if (request.action === "road-project-save")
      schema = request.payload!.schema;
    return {
      schema,
      manifest: { version: "1.0" },
      manifestRevision: "A",
      schemaRevision: "B",
    };
  });
  const wrapper = mount(Workbench, {
    props: { project: "test", manifest: {}, building: false },
    global: {
      plugins: [i18n],
      stubs: {
        RoadPreview: true,
        RoadDraftSection: true,
        RoadStripLibrary: true,
        ModPresentationForm: true,
      },
    },
  });
  try {
    await flushPromises();
    wrapper
      .getComponent({ name: "FSelect" })
      .vm.$emit("update:modelValue", "high");
    await wrapper.get(".add").trigger("click");
    await flushPromises();
    expect(schema.assets[0].density).toBe("high");
    expect(wrapper.find(".editor").exists()).toBe(false);
    await wrapper.get("article footer button").trigger("click");
    expect(wrapper.find(".editor").exists()).toBe(true);
    expect(wrapper.find("select").exists()).toBe(false);
    wrapper
      .getComponent({ name: "FSelect" })
      .vm.$emit("update:modelValue", "left");
    const preview = wrapper.getComponent({ name: "RoadPreview" });
    const switches = wrapper.findAll('.structure-card [role="switch"]');
    expect(
      wrapper.get(".scenes button:nth-child(2)").attributes("disabled"),
    ).toBeDefined();
    await switches[0].trigger("click");
    await switches[1].trigger("click");
    await wrapper.get(".scenes button:nth-child(2)").trigger("click");
    expect(preview.props("streetlights")).toBe("left");
    expect(preview.props("structure")).toBe("bridge");
    await wrapper.get("header button").trigger("click");
    await flushPromises();
    await wrapper.get(".add").trigger("click");
    await flushPromises();
    expect(wrapper.findAll("article")).toHaveLength(2);
    await wrapper.get(".add").trigger("click");
    await flushPromises();
    expect(wrapper.findAll("article")).toHaveLength(3);
    expect(wrapper.find(".add").exists()).toBe(false);
    for (let i = 0; i < 3; i++) {
      const card = wrapper.findAll("article")[i];
      await card.get("footer button:nth-child(2)").trigger("click");
      const menu = wrapper.getComponent({ name: "RoadProjectMenu" });
      expect(menu.props("schema").identity).toBe(
        schema.assets[i].schema.identity,
      );
      await menu.get("textarea").setValue("Menu " + i);
      await menu
        .get('input[aria-describedby="road-unit-cost-hint"]')
        .setValue(String(i * 2));
      const images = menu.findAll(".artwork section");
      for (const [index, ext] of ["png", "jpg"].entries()) {
        vi.mocked(tauriApi.workspace.pickImageFile).mockResolvedValueOnce(
          i + "." + ext,
        );
        await images[index].get("button").trigger("click");
        await flushPromises();
      }
      await wrapper.get("header button").trigger("click");
      await flushPromises();
    }
    expect(
      schema.assets.map((a) => [
        a.schema.description,
        a.schema.unitCost,
        a.schema.menu?.iconPng,
        a.schema.menu?.marqueePng,
      ]),
    ).toEqual(
      [0, 1, 2].map((i) => ["Menu " + i, i * 2, i + ".png", i + ".jpg"]),
    );
    await wrapper.get("nav button:last-child").trigger("click");
    await flushPromises();
    await wrapper.get("main button").trigger("click");
    expect(wrapper.emitted("build")).toHaveLength(1);
  } finally {
    wrapper.unmount();
  }
});
