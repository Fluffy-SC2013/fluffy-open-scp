import { afterEach, expect, it, vi } from "vitest";
import { projectWorkflowAdapter } from "./projectWorkflowAdapter";
const api = vi.hoisted(() => ({ list: vi.fn(), status: vi.fn() }));
vi.mock("@/api", () => ({ tauriApi: { buildQueue: { list: api.list } } }));
vi.mock("@/api/distribution", () => ({ distributionApi: { status: api.status } }));
afterEach(() => vi.resetAllMocks());
it("reads the most recent submitted build without relying on queue ordering or altering history", async () => {
  const jobs = [{ status: "finished", error: null, submittedAtMs: 1 }, { status: "failed", error: "new failure", submittedAtMs: 5 }];
  api.list.mockResolvedValue(jobs);
  expect(await projectWorkflowAdapter.readBuild("Existing")).toEqual({ status: "failed", error: "new failure" });
  expect(jobs[0]!.status).toBe("finished"); expect(api.list).toHaveBeenCalledWith("Existing");
});
it("retains save-folder requirements separately from package readiness", async () => {
  api.status.mockResolvedValue({ enabled: true, artifact: "export.scmod", installable: false, requiresSaveDirectory: true });
  expect(await projectWorkflowAdapter.readDistribution("Existing")).toEqual({ enabled: true, hasArtifact: true, installable: false, needsSaveDirectory: true });
});
