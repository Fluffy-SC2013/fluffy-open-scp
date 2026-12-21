import { expect, it } from "vitest";
import { mount } from "@vue/test-utils";
import { nextTick } from "vue";
import { i18n } from "@/locales";
import { fnv1NameId } from "@/pages/packages/components/unit-inspector/spawnerAnchor";
import { projectChecks, sceneChecks } from "./sceneChecks";
import SceneIssues from "./SceneIssues.vue";
import { buildingFailure, buildingNotice } from "./buildingFeedback";

const anchors = (count: number) => Array.from({length:count},(_,i) => ({
  kind:"spawner", spawnerId:{instance:fnv1NameId(i ? "anchor" + (i + 1) : "anchor")}
}));
const office = {editor:{workbench:{logic:{params:{info:{w1:30}}}}},units:anchors(3)};
const side = (angle: number, size = [95,152]) => ({
  lot:{size}, editor:{workbench:{streetFacingDegrees:angle,assetPath:"model.lotm"}}
});

it("checks only quarter turns, without a maximum frontage or a square lot requirement",()=>{
  for(const angle of [0,90,180,270]) {
    expect(sceneChecks(side(angle),"D",[83,136.78])).toHaveLength(angle%180 ? 1 : 0);
    expect(sceneChecks(side(angle,[137,152]),"D",[83,136.78])).toEqual([]);
    expect(sceneChecks(side(angle,[260,300]),"wide",[244,99])).toEqual([]);
    expect(sceneChecks(side(angle,[260,110]),"wide",[244,99])).toHaveLength(angle%180 ? 1 : 0);
  }
});

it("counts compatible unique anchors and respects explicit presets and ambient scenes",()=>{
  expect(sceneChecks(office,"B")[0].values).toEqual({have:3,need:4});
  expect(sceneChecks({...office,units:anchors(4)},"B")).toEqual([]);
  expect(sceneChecks({...office,units:[...anchors(3),...anchors(1),{kind:"spawner",spawnerId:{instance:123}}]},"B")[0].values.have).toBe(3);
  expect(sceneChecks({units:anchors(2)},"C")).toEqual([]);
  expect(sceneChecks({...office,units:[]},"C")).toEqual([]);
  expect(sceneChecks({...office,units:[{kind:"spawner",performancePresets:["native"]}]},"C")[0].key).toBe("unknownPerformance");
});

it("lists B and D together, emits a location and updates both languages in place",async()=>{
  const rows = ["B","D"].map(name=>({name,project:name.toLowerCase().repeat(32)}));
  const issues = await projectChecks("HQ", async root=>root==="HQ"?{editor:{workbench:{nearbyDraft:rows}}}:root.endsWith("b")?office:side(90),async()=>[83,136.78]);
  expect(issues.map(i=>i.name)).toEqual(["B","D"]);
  const saved = i18n.global.locale.value;
  i18n.global.locale.value = "zh-CN";
  const view = mount(SceneIssues,{props:{issues},global:{plugins:[i18n]}});
  try {
    expect(view.text()).toContain("当前有 3");
    expect(view.text()).toContain("137 米");
    await view.findAll("button")[1].trigger("click");
    expect(view.emitted("locate")?.[0]).toEqual([issues[1]]);
    const t = i18n.global.t;
    expect(buildingFailure("[compute-identity] ANNEX Oracle-B: [scene-semantics] [spawner] native vignette 2A29A2A5 requires 4 compatible authored anchors",t)).toContain("Oracle-B 的演出需要 4");
    expect(buildingFailure("ANNEX Oracle-D: [scene-semantics] street placement: enlarge the Lot to at least 136.78 on both axes",t)).toContain("137 米");
    expect(buildingNotice("loop Labor: bundles",t,"zh-CN")).toContain("岗位");
    i18n.global.locale.value = "en-US";
    await nextTick();
    expect(view.text()).toContain("3 compatible");
    expect(view.text()).toContain("137 m");
  } finally {view.unmount(); i18n.global.locale.value=saved;}
});

it("explains named positions before build and offers rebinding only for a complete generic set",async()=>{
  const preset="willis-195CD654";
  const units=anchors(4).map((u,index)=>({...u,index,performancePresets:index===1?[preset]:[]}));
  const scene={units, editor:{workbench:{logic:{params:{tour:{type:"tourism"}}}}}};
  const issues=sceneChecks(scene,"");
  expect(issues).toHaveLength(1);
  expect(issues[0]).toMatchObject({owner:1,values:{need:4,have:0,missing:4}});
  const plan=issues[0].rebind!;
  expect(plan[0]).toEqual({index:1,instance:0x3b8adfe0});
  const saved=i18n.global.locale.value;
  i18n.global.locale.value="zh-CN";
  const view=mount(SceneIssues,{props:{issues,editable:true},global:{plugins:[i18n]}});
  try {
    expect(view.text()).toContain("威利斯大厦");
    expect(view.text()).toContain("还缺 4");
    await view.get(".repair").trigger("click");
    expect(view.emitted("repair")?.[0]).toEqual([issues[0]]);
    i18n.global.locale.value="en-US";
    await nextTick();
    expect(view.text()).toContain("Willis Tower");
    expect(view.text()).toContain("Bind the 4");
    for(const {index,instance} of plan) {
      units[index].spawnerId.instance=instance;
      const pending=sceneChecks(scene,"");
      if(pending.length)expect(pending[0].rebind).toBeUndefined();
    }
    expect(sceneChecks(scene,"")).toEqual([]);
    units.pop();
    expect(sceneChecks(scene,"")[0].values.missing).toBe(1);
  } finally {view.unmount();i18n.global.locale.value=saved}
});
