import { computed, ref } from "vue";
import { command } from "@/api/tauri";
export interface NumericField {
  id: string; group: string; hash: number; original: number; owner: string;
  minimum: number; maximum: number; step: number;
}
export interface UpcomingNumericField { id: string; group: string; original: number | null }
export interface NumericAsset {
  id: string; input: string; name: string; core: string | null;
  reason: string | null; fields: NumericField[]; edits: Record<string, number>;
  pendingFields?: UpcomingNumericField[];
  resourceInfo?: { propertyCount: number; numericCount: number; properties: {hash:string; type:string; value:number | number[]; owner:string}[] } | null;
}
export interface NumericDocument { documentRevision: string | null; assets: NumericAsset[] }
export function canonicalTgi(value: string): string | null {
  const trimmed = value.trim();
  return /^00b1b104:[0-9a-f]{8}:[0-9a-f]{8}$/i.test(trimmed) ? trimmed.toUpperCase() : null;
}
export function modifiedCount(asset: NumericAsset): number {
  return asset.fields.filter(field => asset.edits[field.id] !== undefined && asset.edits[field.id] !== field.original).length;
}
export function numericError(cause: unknown): { key: string; detail: string } {
  const detail = cause && typeof cause === "object" && "message" in cause ? String(cause.message) : String(cause);
  const match = detail.match(/numericStudio\.errors\.[a-zA-Z]+/);
  return { key: match?.[0] ?? "numericStudio.errors.request", detail };
}
export function useNumericProject(project: () => string) {
  const document = ref<NumericDocument>({ documentRevision: null, assets: [] });
  const busy = ref(false);
  const ready = ref(false);
  const dirty = ref(false);
  const failure = ref<ReturnType<typeof numericError> | null>(null);
  const validationError = computed(() => { for (const asset of document.value.assets) {
    if (Object.entries(asset.edits).some(([id, value]) => {
    const field = asset.fields.find(field => field.id === id);
    return !field || !Number.isFinite(value) || (value !== field.original
      && (value < field.minimum || value > field.maximum || !Number.isInteger(value)));
    })) return 'numericStudio.errors.value';
    const jobs = ['jobsW1', 'jobsW2', 'jobsW3'].map(id => asset.fields.find(field => field.id === id));
    if (jobs.every(field => field !== undefined) && [...jobs, asset.fields.find(f => f.id === 'minimumWorkers')].some(field => field && asset.edits[field.id] !== undefined && asset.edits[field.id] !== field.original)) {
      const total = jobs.reduce((sum, field) => sum + (asset.edits[field!.id] ?? field!.original), 0);
      const minimum = asset.fields.find(field => field.id === 'minimumWorkers');
      if (total > 100000 || (minimum ? (asset.edits[minimum.id] ?? minimum.original) > total : false)) return 'numericStudio.errors.jobs';
    }
  } return null; });
  const invalid = computed(() => validationError.value !== null);
  async function request(action: string, payload: unknown = {}) {
    return command<NumericDocument>("code_flow", { request: { project: project(), action, payload } });
  }
  async function load() {
    busy.value = true; failure.value = null;
    try { document.value = await request("numeric-project-read"); ready.value = true; dirty.value = false; }
    catch (error) { failure.value = numericError(error); ready.value = false; }
    finally { busy.value = false; }
  }
  async function save(): Promise<boolean> {
    if (!ready.value || busy.value || invalid.value) return false;
    if (!dirty.value) return true;
    busy.value = true; failure.value = null;
    try {
      document.value = await request("numeric-project-save", {
        documentRevision: document.value.documentRevision,
        assets: document.value.assets.map(({ id, name, edits }) => ({ id, name, edits })),
      });
      dirty.value = false; return true;
    } catch (error) { failure.value = numericError(error); return false; }
    finally { busy.value = false; }
  }
  async function add(tgi: string, name: string): Promise<string | null> {
    const canonical = canonicalTgi(tgi);
    if (!canonical || !(await save())) return null;
    busy.value = true; failure.value = null;
    try {
      document.value = await request("numeric-asset-add", { documentRevision: document.value.documentRevision, tgi: canonical, name });
      return document.value.assets.find(asset => asset.input === canonical)?.id ?? null;
    } catch (error) { failure.value = numericError(error); return null; }
    finally { busy.value = false; }
  }
  async function refresh(id: string): Promise<boolean> {
    if (!(await save())) return false;
    busy.value = true; failure.value = null;
    try {
      document.value = await request('numeric-asset-refresh', { documentRevision: document.value.documentRevision, id });
      return true;
    } catch (error) { failure.value = numericError(error); return false; }
    finally { busy.value = false; }
  }
  function patch(assetId: string, fieldId: string, value: number) {
    const asset = document.value.assets.find(asset => asset.id === assetId);
    if (!asset || busy.value) return;
    const field = asset.fields.find(field => field.id === fieldId);
    if (!field) return;
    if (value === field.original) delete asset.edits[fieldId]; else asset.edits[fieldId] = value;
    dirty.value = true;
  }
  function reset(assetId: string) {
    const asset = document.value.assets.find(asset => asset.id === assetId);
    if (asset && !busy.value) { asset.edits = {}; dirty.value = true; }
  }
  function remove(assetId: string) {
    if (busy.value) return;
    document.value.assets = document.value.assets.filter(asset => asset.id !== assetId); dirty.value = true;
  }
  return { document, busy, ready, dirty, failure, invalid, validationError, load, save, add, refresh, patch, reset, remove };
}
