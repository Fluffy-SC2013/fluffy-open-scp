/** Product-level evidence and ports. This module has no Vue, filesystem or Tauri dependency. */
export type WorkflowTarget = "develop" | "actions" | "settings";
export type WorkflowState = "unknown" | "editing" | "none" | "queued" | "running" | "finished" | "failed" | "disabled" | "needsSave" | "blocked" | "ready";
export interface WorkflowBuild {
  phase?: string;
  status: "queued" | "running" | "finished" | "failed";
  error: string | null;
}
export interface WorkflowDistribution {
  enabled: boolean;
  hasArtifact: boolean;
  installable: boolean;
  needsSaveDirectory: boolean;
}
export interface ProjectWorkflowPort {
  readAuthoring?(project: string): Promise<import("./projectAuthoringSteps").AuthoringEvidence>;
  readBuild(projectRoot: string): Promise<WorkflowBuild | null>;
  readDistribution(projectRoot: string): Promise<WorkflowDistribution>;
}
export interface WorkflowEvidence {
  folderExists: boolean;
  loading: boolean;
  build: WorkflowBuild | null | undefined;
  distribution: WorkflowDistribution | undefined;
}
export interface WorkflowRow {
  id: "edit" | "build" | "install";
  state: WorkflowState;
  target: WorkflowTarget;
  enabled: boolean;
}
export function projectWorkflow(evidence: WorkflowEvidence) {
  const { folderExists, loading, build, distribution } = evidence;
  const buildState: WorkflowState = build === undefined ? "unknown" : build?.status ?? "none";
  // A package can be left over from a previous build. Never advertise it as the latest success.
  const pendingBuild = build?.status === "failed" || build?.status === "running" || build?.status === "queued";
  const installState: WorkflowState = !distribution || build === undefined ? "unknown"
    : !distribution.enabled ? "disabled"
      : pendingBuild ? "blocked"
        : !distribution.hasArtifact ? "none"
          : distribution.needsSaveDirectory ? "needsSave"
            : distribution.installable ? "ready" : "blocked";
  const primary: WorkflowTarget = pendingBuild ? "actions"
    : installState === "ready" || installState === "needsSave" ? "settings" : "develop";
  const rows: WorkflowRow[] = [
    { id: "edit", state: folderExists ? "editing" : "unknown", target: "develop", enabled: folderExists },
    { id: "build", state: buildState, target: "actions", enabled: folderExists },
    { id: "install", state: installState, target: "settings", enabled: folderExists },
  ];
  return { rows, primary, disabled: loading || !folderExists };
}
