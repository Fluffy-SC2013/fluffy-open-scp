import { computed, onScopeDispose, shallowRef, watch, type Ref } from "vue";
import { projectWorkflow, type ProjectWorkflowPort, type WorkflowBuild, type WorkflowDistribution } from "@/lib/studio/projectWorkflow";

export interface WorkflowProject { folderExists: boolean; relPath?: string; folderPath?: string | null }
export function useProjectWorkflow(project: Readonly<Ref<WorkflowProject>>, port: ProjectWorkflowPort) {
  const authoring = shallowRef<import("@/lib/studio/projectAuthoringSteps").AuthoringEvidence>();
  const loading = shallowRef(false);
  const build = shallowRef<WorkflowBuild | null>();
  const distribution = shallowRef<WorkflowDistribution>();
  const issues = shallowRef<{ phase: "edit" | "build" | "install"; detail: string }[]>([]);
  let generation = 0;
  onScopeDispose(() => { generation++; });
  const summary = computed(() => projectWorkflow({
    folderExists: project.value.folderExists && Boolean(project.value.folderPath),
    loading: loading.value, build: build.value, distribution: distribution.value,
  }));
  function describe(cause: unknown) {
    return cause && typeof cause === "object" && "message" in cause ? String(cause.message) : String(cause);
  }
  async function refresh() {
    const ticket = ++generation;
    authoring.value = undefined;
    build.value = undefined;
    distribution.value = undefined;
    issues.value = [];
    const root = project.value.folderPath;
    if (!root || !project.value.folderExists) { loading.value = false; return; }
    loading.value = true;
    const [buildResult, distributionResult, authoringResult] = await Promise.allSettled([
      port.readBuild(root), port.readDistribution(project.value.relPath ?? root),
      port.readAuthoring?.(project.value.relPath ?? root),
    ]);
    if (ticket !== generation) return;
    const errors: typeof issues.value = [];
    if (buildResult.status === "fulfilled") build.value = buildResult.value;
    else errors.push({ phase: "build", detail: describe(buildResult.reason) });
    if (distributionResult.status === "fulfilled") distribution.value = distributionResult.value;
    else errors.push({ phase: "install", detail: describe(distributionResult.reason) });
    if (authoringResult.status === "fulfilled") authoring.value = authoringResult.value;
    else errors.push({ phase: "edit", detail: describe(authoringResult.reason) });
    issues.value = errors;
    loading.value = false;
  }
  watch(() => [project.value.folderPath, project.value.folderExists, project.value.relPath], refresh, { immediate: true });
  return { authoring, summary, build, loading, issues, refresh };
}
