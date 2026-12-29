import { afterEach, expect, it, vi } from "vitest";
import { projectWorkflowAdapter } from "./projectWorkflowAdapter";
const api = vi.hoisted(() => ({ invoke: vi.fn(), list: vi.fn(), status: vi.fn(), readText: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: api.invoke }));
vi.mock("@/api", () => ({ tauriApi: { buildQueue: { list: api.list }, workspace: { codeReadText: api.readText } } }));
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

it("follows saved schema paths and distinguishes first-save absence from unreadable data", async () => {
  api.readText.mockResolvedValueOnce({ content: JSON.stringify({ mod_type: "map", map_editor: { schema: "schemas/map/editor-abc.json" } }) }).mockResolvedValueOnce({ content: JSON.stringify({ cities: [] }) });
  api.invoke.mockResolvedValueOnce({ render: "Missing retail shader library" });
  const evidence = await projectWorkflowAdapter.readAuthoring!("Map");
  expect(api.invoke).toHaveBeenCalledWith("code_flow", { request: { project: "Map", action: "map-editor-check-saved" } });
  expect(evidence.mapChecks?.render).toBe("Missing retail shader library");
  expect(evidence.document).toEqual({ cities: [] });
  expect(api.readText).toHaveBeenLastCalledWith("Map", "schemas/map/editor-abc.json");
  api.readText.mockResolvedValueOnce({ content: '{"mod_type":"picture_filter"}' }).mockRejectedValueOnce({ code: "not_found" });
  expect(await projectWorkflowAdapter.readAuthoring!("New")).toEqual({ manifest: { mod_type: "picture_filter" } });
  api.readText.mockResolvedValueOnce({ content: '{"mod_type":"picture_filter"}' }).mockResolvedValueOnce({ content: "invalid JSON" });
  expect((await projectWorkflowAdapter.readAuthoring!("Broken")).readError).toContain("schemas/picture_filter/filters.json");
});

it("keeps the failed event text and its phase together when the queue omitted the final error", async () => {
  const error = "Missing retail shader library";
  api.list.mockResolvedValue([{ status: "failed", error: null, events: [
    { stage: "map::saved_project", kind: { type: "failed" }, detail: error },
  ] }]);
  expect(await projectWorkflowAdapter.readBuild("Map")).toEqual({ status: "failed", phase: "map::saved_project", error });
});

it("preserves saved fields and reports an unavailable environment check separately", async () => {
  api.readText.mockResolvedValueOnce({ content: JSON.stringify({ mod_type: "map", author: "Test" }) });
  api.invoke.mockRejectedValueOnce({ message: "source inaccessible" });
  const result = await projectWorkflowAdapter.readAuthoring!("Map");
  expect(result).toMatchObject({ manifest: { author: "Test" }, mapCheckError: "source inaccessible" });
  expect(result.mapChecks).toBeUndefined();
});
