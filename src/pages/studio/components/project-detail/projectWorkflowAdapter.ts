import { tauriApi } from "@/api";
import { distributionApi } from "@/api/distribution";
import type { ProjectWorkflowPort } from "@/lib/studio/projectWorkflow";

/** Existing native contracts implement the product's read-only port; no extra build route. */
export const projectWorkflowAdapter: ProjectWorkflowPort = {
  async readBuild(projectRoot) {
    const jobs = await tauriApi.buildQueue.list(projectRoot);
    const latest = [...jobs].sort((a, b) => b.submittedAtMs - a.submittedAtMs)[0];
    return latest ? { status: latest.status, error: latest.error } : null;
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
