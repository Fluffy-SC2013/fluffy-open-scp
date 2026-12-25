import { beforeEach, expect, it, vi } from "vitest";
import { automaticLods, childProject, replaceAnnexModel } from "./annexProject";

const mocks = vi.hoisted(() => ({
  read: vi.fn(),
  generate: vi.fn(),
  command: vi.fn(),
  codeReadText: vi.fn(),
  codeWriteText: vi.fn(),
}));
vi.mock("@/api", () => ({ tauriApi: { workspace: mocks } }));
vi.mock("@/api/tauri", () => ({ command: mocks.command }));
vi.mock("./lodPreview", () => ({ readLod: mocks.read }));
vi.mock("./generateLod", () => ({ generateLod: mocks.generate }));
vi.mock("./useWorkbenchAsset", () => ({ useWorkbenchAsset: vi.fn() }));
vi.mock("./authoredLotStore", () => ({ saveAuthoredLot: vi.fn() }));
beforeEach(() => {
  vi.resetAllMocks();
  mocks.read.mockImplementation(async (_project, asset) => ({ glbs: [asset] }));
  mocks.generate.mockImplementation(async (_meshes, level) => ["mesh" + level]);
  mocks.command.mockImplementation(async (_cmd, { request }) => ({
    asset: request.payload.meshes[0],
  }));
});
it("derives each level from the previous one without replacing authored levels", async () => {
  const project = childProject("campus", {
    name: "B",
    slot: 0,
    model: "source",
    project: "b".repeat(32),
    limit: 1,
    radius: 500,
  });
  expect(project).toBe("campus/annexes/" + "b".repeat(32));
  expect(await automaticLods(project, "source")).toEqual([
    "mesh2",
    "mesh3",
    "mesh4",
  ]);
  expect(mocks.read.mock.calls.map((r) => r[1])).toEqual([
    "source",
    "mesh2",
    "mesh3",
  ]);
  expect(await automaticLods(project, "source", ["manual"])).toEqual([
    "manual",
    "mesh3",
    "mesh4",
  ]);
  mocks.generate.mockResolvedValueOnce([]);
  expect(await automaticLods(project, "source", ["manual"])).toEqual([
    "manual",
  ]);
});
it("updates just the model set on replacement and uses optimistic revision checks", async () => {
  const original = {
    lot: { size: [90, 50] },
    units: [{ kind: "light" }],
    editor: {
      workbench: {
        assetPath: "old",
        menu: { label: "B" },
        logic: { nodes: [{ id: "office" }] },
        lodModels: ["old2"],
      },
    },
  };
  mocks.codeReadText.mockResolvedValue({
    revision: "r2",
    content: JSON.stringify(original),
  });
  await replaceAnnexModel("child", "source", true);
  const [project, path, content, rev] = mocks.codeWriteText.mock.calls[0];
  expect([project, path, rev]).toEqual(["child", "asset.lot.json", "r2"]);
  expect(JSON.parse(content)).toMatchObject({
    ...original,
    editor: {
      workbench: {
        ...original.editor.workbench,
        assetPath: "source",
        lodModels: ["mesh2", "mesh3", "mesh4"],
      },
    },
  });
  mocks.generate.mockRejectedValueOnce(new Error("blocked"));
  await expect(replaceAnnexModel("child", "bad", false)).rejects.toThrow(
    "blocked",
  );
  expect(mocks.codeWriteText).toHaveBeenCalledTimes(1);
});
