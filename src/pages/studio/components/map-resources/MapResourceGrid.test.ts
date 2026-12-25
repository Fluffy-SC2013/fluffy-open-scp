import { mount } from "@vue/test-utils";
import { expect, it, vi } from "vitest";
import { i18n } from "@/locales";
import MapResourceGrid from "./MapResourceGrid.vue";

it("supports keyboard edits and disables input when editing is unavailable", async () => {
  const context = vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null);
  const wrapper = mount(MapResourceGrid, { props: { maps: [], bounds: [-1024, -1024, 1024, 1024], layer: 42, color: "#ffffff", editing: true }, global: { plugins: [i18n] } });
  try {
    const canvas = wrapper.get("canvas");
    expect(canvas.attributes("aria-label")).toBe("城市资源编辑网格");
    await canvas.trigger("keydown", { key: "ArrowRight" });
    await canvas.trigger("keydown", { key: "Enter" });
    expect(wrapper.emitted("stroke")?.[0]).toEqual([[[16, 0]]]);
    await wrapper.setProps({ editing: false });
    await canvas.trigger("keydown", { key: " " });
    expect(wrapper.emitted("stroke")).toHaveLength(1);
  } finally { wrapper.unmount(); context.mockRestore(); }
});
