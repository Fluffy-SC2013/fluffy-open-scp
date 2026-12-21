import { createPinia, setActivePinia } from "pinia";
import { expect, it, vi } from "vitest";
import type { ResourcePage } from "@/api/tauri";
import { useGamePackagesStore } from "./gamePackages";

const source = vi.hoisted(() => ({
  listResources: vi.fn(),
  openPackage: vi.fn(), resolveNames: vi.fn(), listPackageFiles: vi.fn(), previewResource: vi.fn(),
  closePackage: vi.fn(),
}));
vi.mock("@/api/data-source", () => ({
  createDataSource: () => source,
  localDemoConfig: () => null,
}));

it("keeps the first unfiltered page when an older search finishes after clearing", async () => {
  setActivePinia(createPinia());
  const store = useGamePackagesStore();
  const unfiltered: ResourcePage = {
    items: [], offset: 0, total: 200, limit: 100, typeCounts: [],
  };
  store.opened = [{
    package: {
      packageId: 1, path: "sample.package", kind: "Dbpf", size: 0,
      majorVersion: 1, minorVersion: 0, entryCount: unfiltered.total,
    },
    resources: unfiltered,
  }];
  store.activePackageId = 1;
  const filtered = { ...unfiltered, total: 1 };
  let finishSearch!: (page: ResourcePage) => void;
  source.listResources
    .mockReturnValueOnce(new Promise<ResourcePage>((resolve) => { finishSearch = resolve; }))
    .mockResolvedValueOnce(unfiltered);

  const searching = store.applyFilter("tower");
  await store.applyFilter("");
  finishSearch(filtered);
  await searching;

  expect(source.listResources).toHaveBeenLastCalledWith(1, 0, 100, undefined, undefined);
  expect(store.filter).toBe("");
  expect(store.activePage).toEqual(unfiltered);
  expect(store.loadingPackage).toBe(false);
});

it("removes a tab on the first click even when its backend handle is already closed", async () => {
  setActivePinia(createPinia());
  const store = useGamePackagesStore();
  const page = { items: [], offset: 0, total: 0, limit: 100, typeCounts: [] };
  store.opened = [1, 2].map((packageId) => ({
    package: {
      packageId, path: `${packageId}.package`, kind: "Dbpf", size: 0,
      majorVersion: 1, minorVersion: 0, entryCount: 0,
    },
    resources: page,
  }));
  store.choosePackage(1);
  let rejectClose!: (error: { code: string }) => void;
  source.closePackage.mockImplementationOnce(() => new Promise((_resolve, reject) => {
    rejectClose = reject;
  }));

  const closing = store.closePackage(1);
  expect(store.opened.map((item) => item.package.packageId)).toEqual([2]);
  expect(store.activePackageId).toBe(2);
  await store.closePackage(1);
  rejectClose({ code: "not_found" });
  await closing;
  expect(source.closePackage).toHaveBeenCalledTimes(1);
  expect(store.opened.map((item) => item.package.packageId)).toEqual([2]);
});

it("shares duplicate opens and isolates late names and previews across package switches", async () => {
  setActivePinia(createPinia());
  const store = useGamePackagesStore();
  const item = { tgi: { typeId: 1, group: 2, instance: 3 }, offset: 0, storedSize: 1,
    decompressedSize: 1, compressed: false };
  const file = { name: "one", path: "one.package", size: 1 };
  const other = { ...file, path: "two.package" };
  source.openPackage.mockImplementation(async (path: string) => ({
    package: { path, packageId: path === file.path ? 1 : 2 },
    resources: { items: [item], total: 1, offset: 0, typeCounts: [], limit: 100 },
  }));
  let finish!: (names: unknown[]) => void;
  source.resolveNames.mockReturnValueOnce(new Promise(resolve => { finish = resolve; }))
    .mockResolvedValue([{ tgi: item.tgi, displayName: "second" }]);
  await Promise.all(Array.from({ length: 10 }, () => store.openFile(file)));
  expect(source.openPackage).toHaveBeenCalledTimes(1);
  expect(store.opened).toHaveLength(1);
  let preview!: (response: unknown) => void;
  source.previewResource.mockReturnValueOnce(new Promise(resolve => { preview = resolve; }));
  const old = store.selectResource(item);
  await store.openFile(other);
  finish([{ tgi: item.tgi, displayName: "first" }]);
  preview({ kind: "text", text: "stale" });
  await old;
  expect(store.preview).toBeNull();
  expect(store.resourceLabel(item)).toBe("second");
  await store.openFile(file);
  expect(source.openPackage).toHaveBeenCalledTimes(2);
});

it("does not replace the latest folder when an old listing arrives", async () => {
  setActivePinia(createPinia());
  const store = useGamePackagesStore();
  let finish!: (files: unknown[]) => void;
  source.listPackageFiles.mockReturnValueOnce(new Promise(resolve => { finish = resolve; }))
    .mockResolvedValueOnce([{ path: "new" }]);
  const old = store.selectFolder("old");
  await store.selectFolder("new");
  finish([{ path: "old" }]);
  await old;
  expect(store.files).toEqual([{ path: "new" }]);
});
