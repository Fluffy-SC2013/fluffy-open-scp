import { describeBehaviorConflict } from "./behaviorBuildDiagnostics";
import { unsupportedPanelItems } from "./panel-editor/panelBuildDiagnostic";
import { assetGuidance, buildIssue, mapReadback } from "@/lib/buildGuidance";
import { buildQueueErrorKey } from "@/lib/buildQueueError";
import { useI18n } from "vue-i18n";
import { buildingFailure } from "./buildingFeedback";

export function useBuildFeedback() {
  const { t, te } = useI18n();
  function buildError(message: string, phase?: string): string {
    const phaseId = phase ?? message.match(/^\[([\w:-]+)\]/)?.[1];
    const detail = message.trim();
    // Each line is a separate backend diagnostic. Keep the original order and
    // do not infer a cause from the stage or from a neighboring diagnostic.
    if (detail.includes("\n")) {
      return detail.split(/\r?\n/).filter(line => line.trim()).map(line => buildError(line, phaseId)).join(" ");
    }
    const reason = detail.replace(/^\[([\w:-]+)\]\s*/, (prefix, id) => id === phaseId ? "" : prefix);
    if (!detail) return t("buildStages.failed");
    const fields = Array.from(reason.matchAll(/(?:^|metadata:\s*)Missing (author|description|version|name)(?=$|[;,.])/gi),
      match => t("mapEditor." + match[1]!.toLowerCase()));
    if (fields.length) return t("buildStages.metadata", {
      fields: fields.join(" / "),
      panel: t(phaseId === "map::saved_project" ? "mapEditor.basic" : "studio.assetWorkbench.projectConfig.tabBasic"),
    });
    const language = detail.match(/(?:Missing|Expected four nonempty) map labels for ([\w-]+)/)?.[1];
    if (language) return t("buildStages.mapLanguage", { language });
    const path = detail.match(/Missing map (?:source|build dependency) (.+)/)?.[1];
    if (path) return t("buildStages.missingSource", { path });
    const boundary = detail.match(/map\.routes\.(outside|reentry): (.+)/);
    if (boundary) return t("buildStages." + boundary[1], { id: boundary[2] });
    const id = detail.match(/map\.routes\.zeroLength: (.+)/)?.[1];
    if (id) return t("buildStages.routeDetail", { id });
    const readback = mapReadback(message, t);
    if (readback) return readback;
    const building = buildingFailure(message, t);
    if (building) return building;
    if (message.includes("game_directory_required_to_build_runtime"))
      return t("distribution.runtimeSourceRequired");
    const key = message.match(
      /\b(?:numericStudio\.errors|mapEditor|mapResources|rasterEditor|filterStudio\.errors)\.[a-zA-Z0-9_]+\b/,
    )?.[0];
    if (key && te(key)) return t(key);
    if (message.includes("map.terrain.invalidBrush")) return t("mapEditor.invalidStroke");
    if (message.includes("Missing water level")) return t("mapEditor.invalidSeaLevel");
    if (message.includes("map.routes.invalidRoute")) return t("mapEditor.invalidRoute");
    const issue = buildIssue(message);
    if (issue) return t("buildStages." + issue);
    for (const [code] of reason.matchAll(/\b(?:camera|road)_[a-z0-9_]+\b/g)) {
      if (te("buildDiagnostics." + code)) return t("buildDiagnostics." + code);
    }
    const found = buildQueueErrorKey(message);
    if (found && te(found)) return t(found);
    if (/\broad_frontage_donor_missing\b/.test(message))
      return t("roadAsset.frontage.donorMissing");
    if (/\broad_unit_cost_invalid\b/.test(message))
      return t("roadAsset.project.unitCostInvalid");
    if (/\broad_unit_cost_resource_missing\b/.test(message))
      return t("roadAsset.project.unitCostResourceMissing");
    if (/\broad_draft_end_cap_missing\b/.test(message))
      return t("roadAsset.project.endCapMissing");
    const roadDiagnostic = message.match(
      /\broad_draft_(layout_unsupported|empty|base_invalid)\b/,
    );
    if (roadDiagnostic?.[1] === "layout_unsupported")
      return t("roadAsset.draft.unsupported");
    if (roadDiagnostic?.[1] === "empty") return t("roadAsset.draft.emptyBuild");
    if (roadDiagnostic?.[1] === "base_invalid")
      return t("roadAsset.draft.chooseBase");
    const pair = message.match(
      /\bBEHAVIOR_LEAF_CONFLICT:\s*([\w-]+)\/([\w-]+)/,
    );
    if (pair) return describeBehaviorConflict(pair[1], pair[2], t);
    const missingTowerLayout = message.match(
      /\bPANEL_TOWER_LAYOUT_MISSING:([\w-]+):([\w:]+)/,
    );
    if (missingTowerLayout) {
      const [, id, resource] = missingTowerLayout;
      const key = `panelEditor.components.${id}`;
      return t("panelEditor.towerLayoutMissing", {
        name: te(key) ? t(key) : id,
        resource,
      });
    }
    if (/\bPANEL_TOWER_OPERATIONS_REQUIRE_COMPONENTS\b/.test(message))
      return t("panelEditor.towerOperationsRequireComponents");
    const unsupportedItems = unsupportedPanelItems(message);
    if (unsupportedItems.length) {
      const items = unsupportedItems.map(({ view, id }) => {
        const key = `panelEditor.components.${id}`;
        const name = te(key) ? t(key) : id;
        return view
          ? t("panelEditor.controlLocation", {
              view: t(`panelEditor.${view}`),
              name,
            })
          : name;
      });
      return t("panelEditor.unsupportedControls", {
        items: items.join(t("panelEditor.controlSeparator")),
      });
    }
    for (const [code] of message.matchAll(/\b[A-Z][A-Z0-9]+(?:_[A-Z0-9]+)+\b/g)) {
      const key = code.startsWith("DECAL_")
        ? "studio.assetWorkbench.decalBuildError." + code.slice(6)
        : "studio.assetWorkbench.behaviorSheet.buildError." + code.replace(/^TOURISM_/, "");
      if (te(key)) return t(key);
      if (code.startsWith("PANEL_RUNTIME_") && te("panelEditor.runtimeErrors." + code))
        return t("panelEditor.runtimeErrors." + code);
      if (te("buildDiagnostics." + code)) return t("buildDiagnostics." + code);
      const guide = assetGuidance(code);
      if (guide) return t("buildStages." + guide);
    }
    return reason ? t("buildStages.unknownFailure", { reason }) : t("buildStages.failed");
  }

  return { buildError };
}
