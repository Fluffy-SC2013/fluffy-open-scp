type Translate = (key: string, values?: Record<string, string | number>) => string;

export function buildingFailure(message: string, t: Translate) {
  const name = message.match(/ANNEX (.+?): \[/)?.[1] ?? t("buildStages.main");
  const anchors = message.match(/requires (\d+) compatible authored anchors/);
  if (anchors) return t("buildStages.anchorError", {name, need: anchors[1]});
  const edge = message.match(/enlarge the Lot to at least ([\d.]+)/);
  if (edge) return t("buildStages.edge", {name, size: Math.ceil(Number(edge[1]))});
}

export function buildingNotice(message: string, t: Translate, locale: string) {
  if (!locale.startsWith("zh") || !/[a-z]{3}/i.test(message)) return message;
  const key = [
    ["loop Labor:", "labor"], ["labor loop:", "category"],
    ["family=generic", "generic"], ["behavior templates:", "templates"],
  ].find(([prefix]) => message.startsWith(prefix))?.[1];
  return t("buildStages." + (key ?? "diagnostic"));
}
