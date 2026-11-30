import { mount } from "@vue/test-utils";
import { nextTick } from "vue";
import { expect, it } from "vitest";
import { i18n } from "@/locales";
import LogicNodeCard from "./LogicNodeCard.vue";
import { addLogicNode, emptyLogicGraph, ensureCoreNode, leafSpec } from "./logicGraph";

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

it("edits hotel wealth through the shared dropdown instead of a native select", async () => {
  const hotel = addLogicNode(emptyLogicGraph(), leafSpec("hotel"), [0, 0]);
  const previous = i18n.global.locale.value;
  i18n.global.locale.value = "en-US";
  const wrapper = mount(LogicNodeCard, {
    attachTo: document.body,
    props: { node: hotel.node, params: { type: "hotel", wealth: 2 }, disabled: false, issues: [] },
    global: { plugins: [i18n], stubs: { BlueprintPortRow: true } },
  });
  try {
    expect(wrapper.find("select").exists()).toBe(false);
    const trigger = wrapper.get<HTMLButtonElement>("button.f-select");
    expect(trigger.text()).toBe("Medium wealth");
    expect(wrapper.get(`label[for="${trigger.attributes("id")}"]`).text()).toBe("Guest wealth tier");
    await trigger.trigger("click");
    await nextTick();
    const options = [...document.querySelectorAll<HTMLButtonElement>('[role="menuitemradio"]')];
    expect(options.map((option) => option.textContent?.trim())).toEqual(["Low wealth", "Medium wealth", "High wealth"]);
    options[2].click();
    await nextTick();
    expect(wrapper.emitted("update-params")).toEqual([[{ wealth: 3 }]]);

    i18n.global.locale.value = "zh-CN";
    await nextTick();
    expect(trigger.text()).toBe("中收入");
  } finally { wrapper.unmount(); i18n.global.locale.value = previous; }
});
