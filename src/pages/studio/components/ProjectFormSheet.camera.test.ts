import { mount } from "@vue/test-utils";
import { expect, it } from "vitest";
import { i18n } from "@/locales";
import Form from "./ProjectFormSheet.vue";
import FSelect from "@/components/ui/FSelect.vue";
it("offers a localized camera mod type and submits it unchanged",async()=>{
  const previous=i18n.global.locale.value;
  const view=mount(Form,{props:{open:true,groups:[]},global:{plugins:[i18n],stubs:{FSheet:{template:'<div><slot /></div>'}}}});
  try {
    i18n.global.locale.value='zh-CN';await view.vm.$nextTick();
    const select=view.getComponent(FSelect);expect(select.props('options')).toContainEqual({value:'camera',label:'摄像机'});
    i18n.global.locale.value='en-US';await view.vm.$nextTick();expect(select.props('options')).toContainEqual({value:'camera',label:'Camera'});
    select.vm.$emit('update:modelValue','camera');await view.findAll('input')[0]!.setValue('Camera fixture');await view.findAll('input')[1]!.setValue('Test');
    await view.get('form').trigger('submit');expect(view.emitted('create')?.[0]?.[4]).toBe('camera');
  } finally {view.unmount();i18n.global.locale.value=previous;}
});
it("offers a localized picture_filter mod type and submits it unchanged",async()=>{
  const previous=i18n.global.locale.value;
  const view=mount(Form,{props:{open:true,groups:[]},global:{plugins:[i18n],stubs:{FSheet:{template:'<div><slot /></div>'}}}});
  try {
    i18n.global.locale.value='zh-CN';await view.vm.$nextTick();
    const select=view.getComponent(FSelect);expect(select.props('options')).toContainEqual({value:'picture_filter',label:'画面滤镜'});
    i18n.global.locale.value='en-US';await view.vm.$nextTick();expect(select.props('options')).toContainEqual({value:'picture_filter',label:'Picture filters'});
    select.vm.$emit('update:modelValue','picture_filter');await view.findAll('input')[0]!.setValue('Picture filters fixture');await view.findAll('input')[1]!.setValue('Test');
    await view.get('form').trigger('submit');expect(view.emitted('create')?.[0]?.[4]).toBe('picture_filter');
  } finally {view.unmount();i18n.global.locale.value=previous;}
});
