import { performancePreset } from "./performanceBindings";

type Translate = (key: string, values?: Record<string, string | number>) => string;

export function buildingFailure(message: string, t: Translate) {
  const name = message.match(/ANNEX (.+?): \[/)?.[1] ?? t("buildStages.main");
  const performance = message.match(/\[performance\] (\S+) requires anchor [\da-f]+/i);
  if (performance) {
    const preset = performancePreset(performance[1]);
    if (preset) return t("buildStages.performanceError", {
      name, show: t("spawnerPanel.performanceCategories." + preset.category),
      need: new Set(preset.anchors.map(a => a.id)).size,
    });
  }
  if (message.includes("[performance] unknown preset") || performance)
    return t("buildStages.unknownPerformance", {name});
  const anchors = message.match(/requires (\d+) compatible authored anchors/);
  if (anchors) return t("buildStages.anchorError", {name, need: anchors[1]});
  const edge = message.match(/enlarge the Lot to at least ([\d.]+)/);
  if (edge) return t("buildStages.edge", {name, size: Math.ceil(Number(edge[1]))});
}

export function buildingNotice(message: string, t: Translate, locale: string) {

  const key = [
    ["loop Labor:", "labor"], ["labor loop:", "category"],
    ["family=generic", "generic"], ["behavior templates:", "templates"],
  ].find(([prefix]) => message.startsWith(prefix))?.[1];
  if (key) return t("buildStages." + key);
  const foreign = locale.startsWith("zh") ? /[a-z]{3}/i : /[一-龥]/;
  return foreign.test(message) ? t("buildStages.diagnostic") : message;
}
