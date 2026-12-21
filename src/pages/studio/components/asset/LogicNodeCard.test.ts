import { mount } from "@vue/test-utils";
import { nextTick } from "vue";
import { expect, it } from "vitest";
import { i18n } from "@/locales";
import LogicNodeCard from "./LogicNodeCard.vue";
import FSelect from "@/components/ui/FSelect.vue";
import { LOGIC_NODE_SPECS, addLogicNode, leafSpec, emptyLogicGraph, ensureCoreNode } from "./logicGraph";

it("exposes only the three job tiers as advanced staffing inputs", () => {
  const info = addLogicNode(emptyLogicGraph(), LOGIC_NODE_SPECS.find(s => s.kind === "building-info")!, [0, 0]);
  const wrapper = mount(LogicNodeCard, {
    props: { node: info.node, params: info.graph.params[info.node.id], disabled: false, issues: [] },
    global: { plugins: [i18n], stubs: { FIcon: true, BlueprintPortRow: true, ShiftScheduleSlider: true } },
  });
  try {
    expect(wrapper.findAll('.logic-advanced input[type="number"]')).toHaveLength(3);
  } finally { wrapper.unmount(); }
});

it("explains the shared building switch in both languages", async () => {
  const core = ensureCoreNode(emptyLogicGraph(), [0, 0]);
  const previous = i18n.global.locale.value;
  i18n.global.locale.value = "en-US";
  const wrapper = mount(LogicNodeCard, {
    props: { node: core.node, params: core.graph.params[core.node.id], disabled: false, issues: [] },
    global: { plugins: [i18n], stubs: { FIcon: true, BlueprintPortRow: true } },
  });
  try {
    expect(wrapper.text()).toContain("one switch");
    i18n.global.locale.value = "zh-CN";
    await nextTick();
    expect(wrapper.text()).toContain("整栋只有一个开关");
  } finally { wrapper.unmount(); i18n.global.locale.value = previous; }
});

it("keeps hotel wealth numeric when edited through the shared select", async () => {
  const hotel = addLogicNode(emptyLogicGraph(), leafSpec("hotel"), [0, 0]);
  const wrapper = mount(LogicNodeCard, {
    props: { node: hotel.node, params: hotel.graph.params[hotel.node.id], disabled: false, issues: [] },
    global: { plugins: [i18n], stubs: { FIcon: true, BlueprintPortRow: true } },
  });
  try {
    wrapper.getComponent(FSelect).vm.$emit("update:modelValue", "3");
    expect(wrapper.emitted("update-params")?.at(-1)).toEqual([{ wealth: 3 }]);
    await wrapper.setProps({ disabled: true });
    expect(wrapper.getComponent(FSelect).props("disabled")).toBe(true);
  } finally { wrapper.unmount(); }
});
