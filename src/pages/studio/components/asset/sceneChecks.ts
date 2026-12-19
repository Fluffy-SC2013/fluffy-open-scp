import { fnv1NameId } from "@/pages/packages/components/unit-inspector/spawnerAnchor";

import { performancePreset } from "./performanceBindings";
type Scene = {
  lot?: {size?: number[]};
  units?: {kind: string; index?: number; spawnerId?: {instance?: number}; performancePresets?: string[]}[];
  editor?: {workbench?: {
    assetPath?: string;
    streetFacingDegrees?: number;
    nearbyDraft?: {name: string; project?: string}[];
    logic?: {params?: Record<string, {w1?: number; w2?: number; w3?: number; type?: string}>};
  }};
};
const generic = new Set(Array.from({length:999}, (_,i) => fnv1NameId(i ? "anchor" + (i+1) : "anchor")));
const workplace = [0x8d4d2706,0x8d4d2705,0x8d4d2704,0x8d4d2703];
const ambient = [0x3b8adfe0,0x3b8adfe3];

export interface SceneIssue {
  name: string;
  key: "anchors" | "edge" | "performance" | "unknownPerformance";
  preset?: string;
  owner?: number;
  rebind?: {index: number; instance: number}[];
  values: Record<string, number>;
}

export function sceneChecks(scene: Scene, name: string, span?: readonly number[]): SceneIssue[] {
  const issues: SceneIssue[] = [];
  const wb = scene.editor?.workbench;
  const [width,depth] = scene.lot?.size ?? [];
  const [x,y] = span ?? [];
  if ([90,270].includes(wb?.streetFacingDegrees ?? 0) && x && y && width && depth &&
      x !== y && Math.min(width, depth) < Math.max(x,y)) {
    issues.push({name,key:"edge",values:{width,depth,x:+x.toFixed(2),y:+y.toFixed(2),size:Math.ceil(Math.max(x,y))}});
  }
  const points = scene.units?.filter(unit => unit.kind === "spawner") ?? [];
  const params = Object.values(wb?.logic?.params ?? {});
  const selected = new Set(points.flatMap(p => p.performancePresets ?? []));
  if (selected.size) {
    const present = new Set(points.map(p => p.spawnerId?.instance));
    for (const id of selected) {
      const preset = performancePreset(id);
      const owner = points.find(p => p.performancePresets?.includes(id));
      if (!preset) {
        issues.push({name,key:"unknownPerformance",owner:owner?.index,values:{}});
        continue;
      }
      const required = [...new Set(preset.anchors.map(a => a.id))];
      const missing = required.filter(key => !present.has(key));
      if (!missing.length) continue;
      const issue: SceneIssue = {name, key:"performance", preset:id, owner:owner?.index,
        values:{ need:required.length, have:required.length-missing.length, missing:missing.length }};
      // Never repurpose named locations or guess which points belong to another show.
      if (selected.size === 1 && points.length === missing.length && owner &&
          points.length === required.length && present.size === points.length &&
          points.every(p => p.index != null && generic.has(p.spawnerId?.instance ?? 0))) {
        issue.rebind = [owner, ...points.filter(p => p !== owner)].map((p,i) => ({
          index:p.index!, instance:required[i],
        }));
      }
      issues.push(issue);
    }
    return issues;
  }
  if (!points.length ||
      params.some(p => /tourism|education|school|college|university/.test(p?.type ?? ""))) return issues;
  const jobs = params.some(p => [p?.w1,p?.w2,p?.w3].some(v => Number(v)>0));
  const required = jobs ? workplace : ambient;
  const ids = new Set(points.map(p => p.spawnerId?.instance).filter((id): id is number => !!id));
  const have = [...ids].filter(id => generic.has(id) || required.includes(id)).length;
  if (have < required.length) issues.push({name,key:"anchors",values:{have,need:required.length}});
  return issues;
}

export async function projectChecks(project: string, read: (root: string) => Promise<Scene>,
  measure: (root: string, path: string) => Promise<number[]>) {
  async function check(root: string, scene: Scene, name: string) {
    const wb = scene.editor?.workbench;
    const span = wb?.assetPath && [90,270].includes(wb.streetFacingDegrees ?? 0)
      ? await measure(root,wb.assetPath).catch(() => undefined) : undefined;
    return sceneChecks(scene,name,span);
  }
  const main = await read(project);
  const children = main.editor?.workbench?.nearbyDraft ?? [];
  return (await Promise.all([check(project,main,""), ...children.map(async row => {
    if (!row.project || !/^[a-f0-9]{32}$/i.test(row.project)) return [];
    const root = project + "/annexes/" + row.project;
    return read(root).then(scene => check(root,scene,row.name)).catch(() => []);
  })])).flat();
}
