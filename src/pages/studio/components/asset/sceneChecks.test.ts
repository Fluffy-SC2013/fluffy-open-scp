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
  expect(sceneChecks({...office,units:[{kind:"spawner",performancePresets:["native"]}]},"C")).toEqual([]);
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
