import { expect, it } from "vitest";
import { mount } from "@vue/test-utils";
import { nextTick } from "vue";
import { i18n } from "@/locales";
import { Switch } from "@/components/ui/switch";
import MapMaximumElevation from "./MapMaximumElevation.vue";
import type { MapDraft } from "./mapProject";
it("persists an absolute game ceiling with a shared Switch, validation and independent water level",async()=>{
  const draft={seaLevel:-900,generation:{nativeHeights:true}} as MapDraft;
  const wrapper=mount(MapMaximumElevation,{props:{modelValue:draft,actualMaximum:1016,
    "onUpdate:modelValue":(value:MapDraft)=>{void wrapper.setProps({modelValue:value});}},global:{plugins:[i18n]}});
  try {
    expect(wrapper.find("input[type=number]").exists()).toBe(false);
    wrapper.findComponent(Switch).vm.$emit("update:modelValue",true);await nextTick();
    const input=wrapper.get("input[type=number]");await input.setValue("0");
    expect(wrapper.props("modelValue").generation.maxElevation).toBe(0);
    expect(wrapper.text()).toContain("900 米");
    await wrapper.setProps({modelValue:{...wrapper.props("modelValue"),seaLevel:-850}});
    expect(wrapper.props("modelValue").generation.maxElevation).toBe(0);
    expect(wrapper.text()).toContain("850 米");
    await input.setValue("2000");expect(wrapper.find('[role="alert"]').exists()).toBe(true);
    expect(wrapper.props("modelValue").generation.maxElevation).toBe(0);
    i18n.global.locale.value="en-US";await nextTick();expect(wrapper.text()).toContain("Maximum elevation");
    wrapper.findComponent(Switch).vm.$emit("update:modelValue",false);await nextTick();
    expect(wrapper.props("modelValue").generation.maxElevation).toBeUndefined();
  } finally {wrapper.unmount();i18n.global.locale.value="zh-CN";}
});
