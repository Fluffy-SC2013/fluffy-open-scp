import { describeBehaviorConflict } from "./behaviorBuildDiagnostics";
import { unsupportedPanelItems } from "./panel-editor/panelBuildDiagnostic";
import { buildQueueErrorKey } from "@/lib/buildQueueError";
import { useI18n } from "vue-i18n";
import { buildingFailure } from "./buildingFeedback";
import { buildStageLabel } from "@/lib/buildStageLabel";

export function useBuildFeedback() {
  const { t, te, locale } = useI18n();
  function buildError(message: string, phase?: string): string {
    const building = buildingFailure(message, t);
    if (building) return building;
    if (message.includes("game_directory_required_to_build_runtime"))
      return t("distribution.runtimeSourceRequired");
    const key = message.match(
      /\b(?:numericStudio\.errors|mapEditor|mapResources)\.[a-zA-Z0-9_]+\b/,
    )?.[0];
    if (key && te(key)) return t(key);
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
    const behaviorDiagnostic = message.match(
      /\b(HOTEL_(?:ROOMS|WEALTH|ROAD_ACCESS|RESOURCE|BUNDLE|FIELD)|FUSION_(?:COMPOSITION|PARAMETER|EP1|MENU_REQUIRED|RESOURCE|BUNDLE|FIELD)|CONTROLNET_(?:COMPOSITION|PARAMETER|EP1|MENU_REQUIRED|RESOURCE|BUNDLE|FIELD)|BEHAVIOR_LEAF_(?:LIMIT|CONFLICT)|BEHAVIOR_COPAN_(?:BASE|SERVICES|RESIDENCE))\b/,
    );
    if (behaviorDiagnostic)
      return t(
        `studio.assetWorkbench.behaviorSheet.buildError.${behaviorDiagnostic[1]}`,
      );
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
    const runtimeDiagnostic = message.match(
      /\b(PANEL_RUNTIME_(?:PATCH_IDENTITY|COMPOSITION_CONFLICT|PATCH_DEPENDENCY|CONTRACT|CAPABILITY|SOURCE))\b/,
    );
    if (runtimeDiagnostic)
      return t(`panelEditor.runtimeErrors.${runtimeDiagnostic[1]}`);
    const containerPanelDiagnostic = message.match(
      /\b(PANEL_CONTAINER_QUERY_UNSUPPORTED|PANEL_CONTAINER_BINDING|PANEL_CONTAINER_POWER_REQUIRED)\b/,
    );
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
    if (containerPanelDiagnostic)
      return t(
        `studio.assetWorkbench.behaviorSheet.buildError.${containerPanelDiagnostic[1]}`,
      );
    const vehicleDiagnostic = message.match(
      /\bVEHICLE_PATH_(RECEIVER|BINDING)\b/,
    );
    if (vehicleDiagnostic) {
      return t(
        `studio.assetWorkbench.behaviorSheet.buildError.VEHICLE_PATH_${vehicleDiagnostic[1]}`,
      );
    }
    const decalDiagnostic = message.match(
      /\bDECAL_(CATEGORY|FIELD|READBACK|SOURCE)\b(?:: ([^\r\n]+))?/,
    );
    if (decalDiagnostic) {
      const [, code, detail] = decalDiagnostic;
      const label = t(`studio.assetWorkbench.decalBuildError.${code}`);
      return detail && !locale.value.startsWith("zh")
        ? `${label} (${detail})`
        : label;
    }
    const templateDiagnostic = message.match(
      /\b(BEHAVIOR_TEMPLATE_(?:PROFILE|PARAMETER|RESOURCE|BUNDLE|FIELD)|RESIDENCE_(?:PATH|FILL_BUNDLE|FILL_INTAKE|GROUND_(?:PROFILE|CAPACITY|VACANT|BUNDLE|ALTERNATE))|OFFICE_(?:PARAMETER|CONFLICT|RESOURCE|FIELD|BUNDLE|LABOR)|COMMERCIAL_(?:PARAMETER|CONFLICT|RESOURCE|FIELD|BUNDLE|ROAD_ACCESS))\b(?:: ([^\r\n]+))?/,
    );
    if (templateDiagnostic) {
      const [, code, detail] = templateDiagnostic;
      const label = t(`studio.assetWorkbench.behaviorSheet.buildError.${code}`);
      return detail && !locale.value.startsWith("zh")
        ? `${label} (${detail})`
        : label;
    }
    const diagnostic = message.match(
      /\bTOURISM_(PROFILE|PARAMETER|QUOTA|MENU|RESOURCE|BUNDLE|ROAD_ACCESS)\b(?:: ([^\r\n]+))?/,
    );
    if (!diagnostic) {
      const phaseId = phase ?? message.match(/^\[([^\]]+)\]/)?.[1];
      if (phaseId)
        return t("buildStages.stageFailed", {
          stage: buildStageLabel(phaseId, t),
        });
      return t("buildStages.failed");
    }
    const [, code, detail] = diagnostic;
    const label = t(`studio.assetWorkbench.behaviorSheet.buildError.${code}`);
    return detail && !locale.value.startsWith("zh")
      ? `${label} (${detail})`
      : label;
  }

  return { buildError };
}
