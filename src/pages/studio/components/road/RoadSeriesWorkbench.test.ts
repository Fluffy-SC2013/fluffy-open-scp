import { mount, flushPromises } from "@vue/test-utils";
import { expect, it, vi } from "vitest";
import { command } from "@/api/tauri";
import { i18n } from "@/locales";
import Workbench from "./RoadSeriesWorkbench.vue";
import type { RoadSeries } from "./roadSeries";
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
      args as { request: { action: string; payload?: { schema: RoadSeries } } }
    ).request;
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
        RoadProjectMenu: true,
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
    await wrapper.get("nav button:last-child").trigger("click");
    await flushPromises();
    await wrapper.get("main button").trigger("click");
    expect(wrapper.emitted("build")).toHaveLength(1);
  } finally {
    wrapper.unmount();
  }
});
