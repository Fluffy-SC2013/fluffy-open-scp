import { invoke } from "@tauri-apps/api/core";
import { buildFailureRecord } from "@/lib/buildFailureRecord";
import { isEngineManifest } from "@/lib/studio/projectCapabilities";
import { authoringSchema, overviewKind, type AuthoringEvidence, type MapChecks } from "@/lib/studio/projectAuthoringSteps";
import { tauriApi } from "@/api";
import { distributionApi } from "@/api/distribution";
import type { ProjectWorkflowPort } from "@/lib/studio/projectWorkflow";

/** Existing native contracts implement the product's read-only port; no extra build route. */
export const projectWorkflowAdapter: ProjectWorkflowPort = {
  async readAuthoring(project) {
    const file = await tauriApi.workspace.codeReadText(project, "package.json");
    const manifest = JSON.parse(file.content);
    const evidence: AuthoringEvidence = { manifest };
    const failed = (path: string, error: unknown) => {
      const detail = error && typeof error === "object" && "message" in error ? String(error.message) : String(error);
      return { ...evidence, readError: [path, detail].filter(Boolean).join(" · ") };
    };
    const kind = overviewKind(manifest);
    if (["code", "gameplay", "legacyMap"].includes(kind) && isEngineManifest(manifest)) {
      try {
        evidence.graph = await invoke("code_flow", { request: { project, action: "inspect" } });
      } catch (error) { return failed("package.json", error); }
      return evidence;
    }
    if (kind === "map") {
      try {
        evidence.mapChecks = await invoke<MapChecks>("code_flow", {
          request: { project, action: "map-editor-check-saved" },
        });
      } catch (error) {
        evidence.mapCheckError = error && typeof error === "object" && "message" in error
          ? String(error.message) : String(error);
      }
    }
    const schema = authoringSchema(manifest);
    if (!schema) return evidence;
    try {
      const source = await tauriApi.workspace.codeReadText(project, schema);
      const parsed = JSON.parse(source.content);
      if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) return failed(schema, "JSON");
      evidence.document = parsed;
    } catch (error) {
      // An authoring schema is created on first save. Preserve other failures.
      if (error && typeof error === "object" && "code" in error && error.code === "not_found") return evidence;
      return failed(schema, error);
    }
    if (["assets", "camera", "picture_filter", "numeric_tuning"].includes(kind)) {
      try {
        evidence.tree = await tauriApi.workspace.codeTree(project);
      } catch (error) { return failed(project, error); }
    }
    if (kind === "assets") {
      try {
        evidence.ground = await invoke("code_flow", { request: { project, action: "asset-editor-check-ground" } });
      } catch (error) {
        evidence.groundError = error && typeof error === "object" && "message" in error
          ? String(error.message) : String(error);
      }
    }
    return evidence;
  },
  async readBuild(projectRoot) {
    const jobs = await tauriApi.buildQueue.list(projectRoot);
    const latest = [...jobs].sort((a, b) => b.submittedAtMs - a.submittedAtMs)[0];
    return latest ? { status: latest.status, ...buildFailureRecord(latest) } : null;
  },
  async readDistribution(projectRoot) {
    const state = await distributionApi.status(projectRoot);
    return {
      enabled: state.enabled,
      hasArtifact: Boolean(state.artifact),
      installable: state.installable,
      needsSaveDirectory: Boolean(state.requiresSaveDirectory && !state.saveDirectory),
    };
  },
};
