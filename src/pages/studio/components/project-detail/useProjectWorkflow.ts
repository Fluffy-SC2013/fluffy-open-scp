import { computed, onScopeDispose, shallowRef, watch, type Ref } from "vue";
import { projectWorkflow, type ProjectWorkflowPort, type WorkflowBuild, type WorkflowDistribution } from "@/lib/studio/projectWorkflow";

export interface WorkflowProject { folderExists: boolean; folderPath?: string | null }
export function useProjectWorkflow(project: Readonly<Ref<WorkflowProject>>, port: ProjectWorkflowPort) {
  const loading = shallowRef(false);
  const build = shallowRef<WorkflowBuild | null>();
  const distribution = shallowRef<WorkflowDistribution>();
  const issues = shallowRef<{ phase: "build" | "install"; detail: string }[]>([]);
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
    build.value = undefined;
    distribution.value = undefined;
    issues.value = [];
    const root = project.value.folderPath;
    if (!root || !project.value.folderExists) { loading.value = false; return; }
    loading.value = true;
    const [buildResult, distributionResult] = await Promise.allSettled([
      port.readBuild(root), port.readDistribution(root),
    ]);
    if (ticket !== generation) return;
    const errors: typeof issues.value = [];
    if (buildResult.status === "fulfilled") build.value = buildResult.value;
    else errors.push({ phase: "build", detail: describe(buildResult.reason) });
    if (distributionResult.status === "fulfilled") distribution.value = distributionResult.value;
    else errors.push({ phase: "install", detail: describe(distributionResult.reason) });
    issues.value = errors;
    loading.value = false;
  }
  watch(() => [project.value.folderPath, project.value.folderExists], refresh, { immediate: true });
  return { summary, build, loading, issues, refresh };
}
