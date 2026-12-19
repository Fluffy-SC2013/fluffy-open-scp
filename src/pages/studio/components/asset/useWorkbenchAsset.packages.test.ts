import { defineComponent, provide } from "vue";
import { flushPromises, mount } from "@vue/test-utils";
import { afterEach, expect, it, onTestFinished, vi } from "vitest";
import { EDITOR_PACKAGES, useEditorPackages } from "@/composables/useEditorPackages";
import { useRasterSession } from "@/components/raster/useRasterSession";
import { projectDecal } from "./projectDecals";
import { prepareAnnex } from "./annexProject";
import { useWorkbenchAsset } from "./useWorkbenchAsset";

const mock = vi.hoisted(() => ({
  meshes: vi.fn(), write: vi.fn(), command: vi.fn(), readSession: vi.fn(), readText: vi.fn(), resolveProps: vi.fn(),
}));
vi.mock("./generateLod", () => ({ generateLod: async () => ["mesh"] }));
vi.mock("@/api", () => ({
  isTauri: () => false,
  tauriApi: {
    raster: { readLotPreviewAtlases: async () => null },
    settings: { get: async () => ({ gameDataPath: "Game" }) },
    workspace: {
      codeReadText: mock.readText, codeWriteText: mock.write, syncAssetDependencies: vi.fn(),
      codeTree: async () => ({ rootPath: "D:/project" }),
    },
    packages: { readLotEditorSession: mock.readSession },
  },
}));
vi.mock("@/api/tauri", () => ({ command: mock.command }));
vi.mock("@/api/data-source", () => ({
  createDataSource: () => ({
    readLotEditorSession: mock.readSession,
    resolvePropModels: mock.resolveProps,
    readLotModelMeshes: mock.meshes,
  }),
}));

afterEach(() => vi.resetAllMocks());

function mountAsset() {
  let asset!: ReturnType<typeof useWorkbenchAsset>;
  let scope!: ReturnType<typeof useEditorPackages>;
  const wrapper = mount(defineComponent({
    setup() {
      const packages = useEditorPackages("assets");
      scope = packages;
      provide(EDITOR_PACKAGES, packages);
      asset = useWorkbenchAsset("project", false, packages);
      return () => null;
    },
  }));
  return { asset, wrapper, scope };
}

it("opens native scenes with the package scope owned by the same component", async () => {
  mock.command.mockResolvedValue({ packageId: 303, path: "D:/Game/SimCity_Game.package" });
  mock.readSession.mockResolvedValue({ units: [], modelLods: [], lotSize: [32, 32] });
  const { asset, wrapper } = mountAsset();
  try {
    await flushPromises();
    const tgi = { typeId: 0x00b1b104, group: 0x40e1c000, instance: 42 };
    await asset.openNative("D:/Game/SimCity_Game.package", tgi);
    await flushPromises();
    expect(mock.command).toHaveBeenCalledWith("acquire_editor_file", { path: "D:/Game/SimCity_Game.package" });
    expect(mock.readSession).toHaveBeenCalledWith(303, tgi);
    expect(asset.ui.value?.loadError).toBe("");
    expect(asset.schemaDocument.value).not.toBeNull();
  } finally {
    wrapper.unmount();
  }
});

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (cause: Error) => void;
  const promise = new Promise<T>((onResolve, onReject) => {
    resolve = onResolve;
    reject = onReject;
  });
  return { promise, resolve, reject };
}

it.each(["donor loaded", "props loaded first", "donor missing", "scene closed"] as const)(
  "publishes the restored model, ground and units together when %s",
  async (outcome) => {
    const assetPath = "assets/models/building.glb";
    const donor = deferred<{ lotAlbedoPng: string }>();
    const props = deferred<{ resolutions: [] }>();
    mock.readText.mockResolvedValue({
      content: JSON.stringify({
        $schema: "openscp.lot-asset/1",
        editor: {
          workbench: {
            source: "glb",
            assetPath,
            lotSize: [32, 48],
            lotStyle: {
              colors: [], colorsAuthored: [], borderColors: [], borderWidths: [],
              borderPatternIndices: [], baseTile: 8,
              sourceLot: { packageId: 12, tgi: { typeId: 1, group: 2, instance: 3 } },
            },
          },
        },
        units: [
          { kind: "light", index: 1 },
          { kind: "prop", index: 2, resourceId: 3 },
          { kind: "pathPoint", index: 3, pointIndex: 0, point: [1, 2, 0] },
        ],
      }),
    });
    mock.command.mockImplementation(async (_command, args) => {
      const path = args.request?.payload?.asset;
      if (path === assetPath) return { base64: btoa('{"asset":{"version":"2.0"},"scenes":[{}]}') };
      if (path === "assets/lot/mask.png") return { base64: "mask" };
      if (path === "assets/lot/albedo.png") return { base64: "saved" };
      throw new Error("missing asset");
    });
    mock.readSession.mockReturnValue(donor.promise);
    mock.resolveProps.mockReturnValue(props.promise);
    const { asset, wrapper } = mountAsset();
    onTestFinished(() => wrapper.unmount());
    const restore = asset.restoreFromProject();
    await vi.waitFor(() => {
      expect(mock.readSession).toHaveBeenCalledOnce();
      expect(mock.resolveProps).toHaveBeenCalledOnce();
    });
    expect(asset.ui.value).toBeNull();
    expect(asset.restoring.value).toBe(true);
    if (outcome === "scene closed") asset.closeAsset();
    if (outcome === "props loaded first") {
      props.resolve({ resolutions: [] });
      await flushPromises();
      expect(asset.ui.value).toBeNull();
    }
    if (outcome === "donor missing") donor.reject(new Error("stale donor package"));
    else donor.resolve({ lotAlbedoPng: "donor" });
    if (outcome !== "props loaded first") {
      await flushPromises();
      expect(asset.ui.value).toBeNull();
      props.resolve({ resolutions: [] });
    }
    expect(await restore).toBe(true);
    expect(asset.restoring.value).toBe(false);
    if (outcome === "scene closed") {
      expect(asset.ui.value).toBeNull();
      return;
    }
    const scene = asset.ui.value!;
    expect(scene.modelPayload?.glbs).toHaveLength(1);
    expect(scene.lotSize).toEqual([32, 48]);
    expect(scene.lotAlbedoPng).toBe(`data:image/png;base64,${outcome === "donor missing" ? "saved" : "donor"}`);
    expect(scene.grouping.lights).toHaveLength(1);
    expect(scene.grouping.props).toHaveLength(1);
    expect(scene.grouping.pathPoints).toHaveLength(1);
    expect(asset.savedDirty.value).toBe(false);
  },
);

it("persists consecutive LOD paths in one scene and protects the primary model", async () => {
  const { asset, wrapper } = mountAsset();
  onTestFinished(() => wrapper.unmount());
  const header = new Uint32Array([0x4d544f4c, 9, 1, 0, 0, 0, 0]);
  const base64 = btoa(String.fromCharCode(...new Uint8Array(header.buffer)));
  mock.command.mockResolvedValue({ base64 });
  expect(asset.setLodModel(2, "two.lotm")).toBe(false);
  await asset.openDraftAsset("one.lotm");
  await flushPromises();
  const saved = () => JSON.parse(asset.schemaJson.value);
  expect(saved().editor.workbench.lodModels).toBeUndefined();
  expect(asset.setLodModel(3, "three.lotm")).toBe(false);
  expect(asset.setLodModel(2, "../two.lotm")).toBe(false);
  expect(asset.setLodModel(2, "two.lotm")).toBe(true);
  expect(asset.setLodModel(3, "three.lotm")).toBe(true);
  expect(asset.setLodModel(4, "four.lotm")).toBe(true);
  expect(asset.setLodModel(3, null)).toBe(false);
  expect(asset.setLodModel(4, null)).toBe(true);
  await flushPromises();
  expect(asset.savedDirty.value).toBe(true);
  await expect(asset.removeModel()).rejects.toThrow("LOD1");
  const content = asset.schemaJson.value;
  expect(saved().editor.workbench.lodModels).toEqual(["two.lotm", "three.lotm"]);
  asset.closeAsset();
  expect(asset.lodModels.value).toEqual([]);
  mock.readText.mockResolvedValue({ content });
  expect(await asset.restoreFromProject()).toBe(true);
  expect(asset.lodModels.value).toEqual(["two.lotm", "three.lotm"]);
  expect(saved().editor.workbench.assetPath).toBe("one.lotm");
  expect(asset.savedDirty.value).toBe(false);
});


it("round trips nearby drafts separately from main LODs and rolls back failed writes", async () => {
  const { asset, wrapper } = mountAsset();
  onTestFinished(() => wrapper.unmount());
  const header = new Uint32Array([0x4d544f4c, 9, 1, 0, 0, 0, 0]);
  mock.command.mockResolvedValue({ base64: btoa(String.fromCharCode(...new Uint8Array(header.buffer))) });
  await asset.openDraftAsset("A.lotm");
  await flushPromises();
  const rows = [..."BCDEF"].map((name, slot) => ({ name, slot, model: name + ".lotm", radius: 500, limit: 1 }));
  mock.write.mockResolvedValueOnce({ revision: "v1" });
  await asset.saveNearby(rows);
  const content = mock.write.mock.calls[0][2];
  expect(JSON.parse(content).editor.workbench.assetPath).toBe("A.lotm");
  asset.closeAsset();
  expect(asset.nearbyDraft.value).toEqual([]);
  mock.readText.mockResolvedValue({ content });
  expect(await asset.restoreFromProject()).toBe(true);
  expect(asset.nearbyDraft.value).toEqual(rows);
  expect(asset.lodModels.value).toEqual([]);
  await expect(asset.removeModel()).rejects.toThrow("LOD1");
  mock.write.mockRejectedValueOnce(new Error("conflict"));
  await expect(asset.saveNearby([])).rejects.toThrow("conflict");
  expect(asset.nearbyDraft.value).toEqual(rows);
});

it("creates an independent scene and three lower LOD bindings without editing the host", async () => {
  const { asset, wrapper, scope } = mountAsset();
  onTestFinished(() => wrapper.unmount());
  const header = new Uint32Array([0x4d544f4c, 9, 1, 0, 0, 0, 0]);
  const base64 = btoa(String.fromCharCode(...new Uint8Array(header.buffer)));
  let level = 1;
  mock.command.mockImplementation(async (_cmd, args) => {
    if (args.request?.action === "create-annex") return {asset:"assets/models/B.lotm"};
    if (args.request?.action === "save-generated-lod") return {asset:"assets/models/lod"+(++level)+".lotm"};
    return {base64};
  });
  mock.readText.mockRejectedValue(new Error("new file"));
  mock.write.mockResolvedValue({revision:"created"});
  const row = await prepareAnnex("campus", {slot:0,name:"B",model:"assets/models/B.lotm",limit:1,radius:500},
    {width:48,depth:56},scope);
  const saved = mock.write.mock.calls.find(r=>r[1]==="asset.lot.json")!;
  expect(saved[0]).toBe("campus/annexes/"+row.project);
  expect(JSON.parse(saved[2]).editor.workbench).toMatchObject({
    menu:{label:"B",enabled:true},lotStyle:{authored:true},
    lodModels:["assets/models/lod2.lotm","assets/models/lod3.lotm","assets/models/lod4.lotm"],
  });
  expect(asset.nearbyDraft.value).toEqual([]);
  expect(asset.sourceAssetPath.value).toBe("");
});

it("reopens project signs, keeps placed snapshots and rolls back failed library saves", async () => {
  const { asset, wrapper } = mountAsset();
  onTestFinished(() => wrapper.unmount());
  const header = new Uint32Array([0x4d544f4c, 9, 1, 0, 0, 0, 0]);
  mock.command.mockResolvedValue({ base64: btoa(String.fromCharCode(...new Uint8Array(header.buffer))) });
  await asset.openDraftAsset("A.lotm");
  await flushPromises();
  const draft = useRasterSession();
  draft.profile.value = "decal-sign";
  draft.create(64,32);
  draft.doc.value!.pixels[0] = 255;
  draft.decal.value.sign = { effect:"marquee", axis:"vertical", speed:0.5 };
  const design = projectDecal(draft.snapshot(), 42);
  mock.write.mockResolvedValue({ revision: "v1" });
  await asset.saveDecalLibrary([design]);
  await asset.placeDecal(design,[1,2,3],()=>true);
  await asset.saveDocument();
  const content = mock.write.mock.calls.at(-1)![2];
  asset.closeAsset();
  mock.readText.mockResolvedValue({ content });
  expect(await asset.restoreFromProject()).toBe(true);
  expect(asset.decalLibrary.value).toEqual([design]);
  mock.write.mockRejectedValueOnce(new Error("conflict"));
  await expect(asset.saveDecalLibrary([])).rejects.toThrow("conflict");
  expect(asset.decalLibrary.value).toEqual([design]);
  await asset.saveDecalLibrary([]);
  const saved = JSON.parse(mock.write.mock.calls.at(-1)![2]);
  expect(saved.editor.workbench.decalLibrary).toBeUndefined();
  expect(saved.units.find((u:{kind:string})=>u.kind==="decal")).toMatchObject({
    materialData:[0.4,0.5,0.1], decalSource:design.source,
  });
});

it("updates generated vehicles in place while retaining manual props", async () => {
  mock.command.mockResolvedValue({ packageId:303, path:"models.package" });
  mock.readSession.mockResolvedValue({ units:[], modelLods:[], lotSize:[32,32] });
  const { asset, wrapper } = mountAsset();
  try {
    const tgi = { typeId:0x2f4e681b, group:0, instance:1 };
    const header = new Uint32Array([0x4d544f4c, 9, 1, 0, 0, 0, 0]);
    mock.command.mockResolvedValue({ base64: btoa(String.fromCharCode(...new Uint8Array(header.buffer))) });
    await asset.openDraftAsset("one.lotm");
    const car = {kind:"prop" as const, resourceId:0xab4dfe1, bin:0, tgi, packagePath:"models.package", packageId:303};
    asset.placeUnit(car,[-3,0,0]);
    const map={width:1,height:1,size:[32,32] as const,center:[0,0] as const,pixels:new Uint8ClampedArray(4),patterns:[],base:8,footprint:new Uint8Array(1)};
    const bays=[-3,0,3].map(x=>({x,y:0,angle:0}));
    const run=(density:number)=>asset.arrangeProps({map,bays},{seed:7,density,trees:0,spacing:3},[car]);
    expect(run(100)?.vehicles).toBe(2);
    expect(run(0)?.vehicles).toBe(0);
    expect(asset.schemaDocument.value?.units).toHaveLength(1);
    expect(run(100)?.vehicles).toBe(2);
    const rows = asset.schemaDocument.value?.units as { id:string; bin:number; transform:{matrix:number[]} }[];
    expect(new Set(rows.map(r=>r.id)).size).toBe(3);
    expect(rows.map(r=>r.transform.matrix[9]).sort((a,b)=>a-b)).toEqual([-3,0,3]);
  } finally { wrapper.unmount(); }
});

it("loads cold placements once per model and ignores closed scene results", async () => {
  mock.command.mockResolvedValue({ packageId: 303, path: "models.package" });
  mock.readSession.mockResolvedValue({ units: [], modelLods: [], lotSize: [32, 32] });
  const { asset, wrapper } = mountAsset();
  try {
    const tgi = { typeId: 0x2f4e681b, group: 0, instance: 0x7210c215 };
    await asset.openNative("models.package", tgi);
    const prop = { kind: "prop" as const, resourceId: 0x2f207d6b, tgi,
      packagePath: "models.package", packageId: 4 };
    const cold = deferred<ArrayBuffer>();
    mock.meshes.mockReturnValueOnce(cold.promise);
    asset.placeUnit(prop, [0, 0, 0]);
    asset.placeUnit(prop, [1, 0, 0]);
    await flushPromises();
    expect(mock.meshes).toHaveBeenCalledExactlyOnceWith(303, tgi);
    expect(asset.pendingPropKeys.size).toBe(1);
    expect(asset.schemaDocument.value?.units).toHaveLength(2);
    asset.ui.value!.edit.undo();
    const bytes = new Uint32Array([0x4d544f4c, 10, 1, 4, 1, 0, 0, 0]).buffer;
    cold.resolve(bytes);
    await flushPromises();
    expect(asset.pendingPropKeys.size).toBe(0);
    expect(asset.schemaDocument.value?.units).toHaveLength(1);
    expect(asset.addedModelPayloads.value.get(`4:${tgi.typeId}:0:${tgi.instance}`)?.glbs).toHaveLength(1);
    asset.placeUnit(prop, [2, 0, 0]);
    await flushPromises();
    expect(mock.meshes).toHaveBeenCalledTimes(1);
    const late = deferred<ArrayBuffer>();
    mock.meshes.mockReturnValueOnce(late.promise);
    asset.placeUnit({ ...prop, tgi: { ...tgi, instance: 7 } }, [3, 0, 0]);
    await flushPromises();
    asset.closeAsset();
    late.resolve(bytes);
    await flushPromises();
    expect(asset.addedModelPayloads.value.size).toBe(0);
  } finally {
    wrapper.unmount();
  }
});

it("keeps manual lamps, applies lighting changes to the editable scene and supports undo",async()=>{
  const header = new Uint32Array([0x4d544f4c, 9, 1, 0, 0, 0, 0]);
  mock.command.mockResolvedValue({ base64: btoa(String.fromCharCode(...new Uint8Array(header.buffer))) });
  const {asset,wrapper}=mountAsset();
  try{
    await asset.openDraftAsset("one.lotm");
    asset.placeUnit({kind:"light",lightType:"Spot"},[1,2,5]);
    const existing=asset.ui.value!.flatUnits[0];
    if(existing.kind!=="light")throw Error("missing lamp");
    const patch={outerRadius:4,innerRadius:1.2,diffuse:3.2,specular:1,length:6,cullDistance:"Max" as const};
    asset.applyLightPlan({added:[{...existing,index:1,lightType:"Line",...patch}],changes:[]});
    const rows=()=>asset.schemaDocument.value!.units as Record<string,unknown>[];
    expect(rows()).toHaveLength(2);
    expect(rows()[0]).toMatchObject({lightType:"Spot",outerRadius:6});
    const original=rows()[0].transform;
    asset.applyLightPlan({added:[],changes:[{index:0,patch}]});
    expect(rows()[0]).toMatchObject({...patch,lightType:"Spot",transform:original});
    expect(rows()[1]).toMatchObject({...patch,lightType:"Line"});
    asset.ui.value!.edit.undo();
    expect(rows()[0].outerRadius).toBe(6);
    asset.ui.value!.edit.undo();
    expect(rows()).toHaveLength(1);
  } finally {wrapper.unmount()}
});
