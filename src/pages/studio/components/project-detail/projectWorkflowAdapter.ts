import { buildFailureRecord } from "@/lib/buildFailureRecord";
import { authoringSchema } from "@/lib/studio/projectAuthoringSteps";
import { tauriApi } from "@/api";
import { distributionApi } from "@/api/distribution";
import type { ProjectWorkflowPort } from "@/lib/studio/projectWorkflow";

/** Existing native contracts implement the product's read-only port; no extra build route. */
export const projectWorkflowAdapter: ProjectWorkflowPort = {
  async readAuthoring(project) {
    const file = await tauriApi.workspace.codeReadText(project, "package.json");
    const manifest = JSON.parse(file.content);
    const schema = authoringSchema(manifest);
    if (!schema) return { manifest };
    try {
      const source = await tauriApi.workspace.codeReadText(project, schema);
      return { manifest, document: JSON.parse(source.content) };
    } catch (error) {
      // An authoring schema is created on first save. Preserve other failures.
      if (error && typeof error === "object" && "code" in error && error.code === "not_found") return { manifest };
      throw error;
    }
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
