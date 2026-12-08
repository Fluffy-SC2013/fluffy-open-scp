import { defineComponent, shallowRef } from "vue";
import { flushPromises, mount } from "@vue/test-utils";
import { expect, it, vi } from "vitest";
import type { ProjectWorkflowPort, WorkflowBuild } from "@/lib/studio/projectWorkflow";
import { useProjectWorkflow } from "./useProjectWorkflow";

it("uses the injected port and ignores stale evidence after switching projects", async () => {
  let finish!: (value: WorkflowBuild | null) => void;
  const port: ProjectWorkflowPort = {
    readBuild: vi.fn((root: string): Promise<WorkflowBuild | null> => root === "A" ? new Promise<WorkflowBuild | null>(resolve => { finish = resolve; }) : Promise.resolve({ status: "failed", error: "B build failure" })),
    readDistribution: vi.fn(async () => ({ enabled: true, hasArtifact: false, installable: false, needsSaveDirectory: false })),
  };
  const project = shallowRef({ folderPath: "A", folderExists: true });
  let state!: ReturnType<typeof useProjectWorkflow>;
  const view = mount(defineComponent({ setup() { state = useProjectWorkflow(project, port); return () => null; } }));
  project.value = { folderPath: "B", folderExists: true }; await flushPromises();
  finish({ status: "finished", error: null }); await flushPromises();
  expect(state.build.value?.error).toBe("B build failure");
  expect(state.summary.value.primary).toBe("actions");
  expect(port.readBuild).toHaveBeenNthCalledWith(2, "B"); view.unmount();
});
it("keeps failures and their phase visible and withholds readiness when history is unknown", async () => {
  const project = shallowRef({ folderPath: "Existing", folderExists: true });
  let state!: ReturnType<typeof useProjectWorkflow>;
  const port: ProjectWorkflowPort = {
    readBuild: async () => { throw { message: "history is unavailable" }; },
    readDistribution: async () => ({ enabled: true, hasArtifact: false, installable: false, needsSaveDirectory: false }),
  };
  const view = mount(defineComponent({ setup() { state = useProjectWorkflow(project, port); return () => null; } }));
  await flushPromises();
  expect(state.issues.value).toEqual([{ phase: "build", detail: "history is unavailable" }]);
  expect(state.summary.value.rows.map(row => row.state)).toEqual(["editing", "unknown", "unknown"]);
  expect(state.loading.value).toBe(false); view.unmount();
});

it("uses the absolute root for history and the relative project for workspace and distribution reads", async () => {
  const port: ProjectWorkflowPort = {
    readBuild: vi.fn(async () => null),
    readDistribution: vi.fn(async () => ({ enabled: true, hasArtifact: false, installable: false, needsSaveDirectory: false })),
    readAuthoring: vi.fn(async () => ({ manifest: { mod_type: "numeric_tuning" } })),
  };
  const project = shallowRef({ folderPath: "D:/mods/Numeric", relPath: "Numeric", folderExists: true });
  const view = mount(defineComponent({ setup() { useProjectWorkflow(project, port); return () => null; } }));
  await flushPromises();
  expect(port.readBuild).toHaveBeenCalledWith("D:/mods/Numeric");
  expect(port.readDistribution).toHaveBeenCalledWith("Numeric");
  expect(port.readAuthoring).toHaveBeenCalledWith("Numeric");
  view.unmount();
});
