import { expect, it } from "vitest";
import { projectWorkflow, type WorkflowEvidence } from "./projectWorkflow";
const base: WorkflowEvidence = { folderExists: true, loading: false, build: null, distribution: undefined };
const archive = { enabled: true, hasArtifact: true, installable: true, needsSaveDirectory: false };
it("starts new projects in editing and never marks unknown evidence as ready", () => {
  const state = projectWorkflow(base);
  expect(state.primary).toBe("develop");
  expect(state.rows.map(row => row.state)).toEqual(["editing", "none", "unknown"]);
  expect(projectWorkflow({ ...base, build: undefined, loading: true }).disabled).toBe(true);
  expect(projectWorkflow({ ...base, build: undefined, distribution: archive }).rows[2]!.state).toBe("unknown");
});
it.each(["failed", "running", "queued"] as const)("prioritizes %s builds over a leftover installable archive", status => {
  const state = projectWorkflow({ ...base, build: { status, error: null }, distribution: archive });
  expect(state.primary).toBe("actions");
  expect(state.rows[2]!.state).toBe("blocked");
});
it("separates native output, absent archives, missing Games and verified installability", () => {
  const build = { status: "finished" as const, error: null };
  const cases = [
    [{ ...archive, enabled: false }, "disabled"],
    [{ ...archive, hasArtifact: false }, "none"],
    [{ ...archive, needsSaveDirectory: true }, "needsSave"],
    [{ ...archive, installable: false }, "blocked"],
    [archive, "ready"],
  ] as const;
  for (const [distribution, expected] of cases) {
    const state = projectWorkflow({ ...base, build, distribution });
    expect(state.rows[2]!.state).toBe(expected);
    if (expected === "ready" || expected === "needsSave") expect(state.primary).toBe("settings");
  }
});
it("blocks navigation into missing project content without fabricating successful completion", () => {
  const state = projectWorkflow({ ...base, folderExists: false, distribution: archive });
  expect(state.disabled).toBe(true); expect(state.rows.every(row => !row.enabled)).toBe(true);
});
