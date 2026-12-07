import { flushPromises, mount } from "@vue/test-utils";
import { afterEach, beforeAll, expect, it, vi } from "vitest";
import { command } from "@/api/tauri";
import { i18n } from "@/locales";
import NumericWorkbench from "./NumericWorkbench.vue";
import NumericAssetEditor from "./NumericAssetEditor.vue";
import NumericCreateDialog from "./NumericCreateDialog.vue";
import ShiftScheduleSlider from "../asset/ShiftScheduleSlider.vue";
import NumericParameterField from "./NumericParameterField.vue";
import { canonicalTgi, type NumericDocument } from "./numericProject";
vi.mock("@/api/tauri", () => ({ command: vi.fn() }));
const tgi = "00B1B104:40E0C000:00000001";
function fixture(): NumericDocument { return { documentRevision: "revision-1", assets: [{
  id: "asset-1", input: tgi, name: "Test building", core: tgi, reason: null,
  fields: [{ id: "constructionCost", group: "costs", hash: 0x0a8a41da, original: 100, owner: tgi, minimum: 0, maximum: 16777216, step: 1 }], edits: {},
}] }; }
beforeAll(() => { HTMLDialogElement.prototype.showModal = function () { this.setAttribute("open", ""); }; });

it("distinguishes decoded read-only resources from failed mappings and translates raw inspection", async () => {
  const source=fixture();
  source.assets[0]={...source.assets[0]!,core:null,reason:'resourceOnly',fields:[],resourceInfo:{propertyCount:12,numericCount:1,properties:[{hash:'12345678',type:'float',value:42,owner:tgi}]}};
  vi.mocked(command).mockResolvedValueOnce(source);
  const page=view();await flushPromises();expect(page.text()).toContain('已读取 · 只读资源');
  await page.get('.numeric-card').trigger('click');
  const editor=page.getComponent(NumericAssetEditor);expect(editor.text()).toContain('已读取 12 项属性');expect(editor.text()).toContain('12345678');expect(editor.text()).toContain('42');expect(editor.find('input').exists()).toBe(false);
  i18n.global.locale.value='en-US';await flushPromises();expect(editor.text()).toContain('Raw numeric values (read-only)');expect(editor.text()).toContain('Read 12 properties');page.unmount();
});
afterEach(() => { vi.resetAllMocks(); i18n.global.locale.value = "zh-CN"; });
function view() { return mount(NumericWorkbench, { props: { project: "Numeric" }, global: { plugins: [i18n], stubs: { FIcon: true } } }); }
it("starts empty, opens one focused creation dialog and records pending mappings", async () => {
  vi.mocked(command).mockResolvedValueOnce({ documentRevision: null, assets: [] });
  const page = view(); await flushPromises();
  expect(page.findAll(".numeric-card")).toHaveLength(0); expect(page.find(".empty-card").exists()).toBe(true);
  await page.get(".empty-card button").trigger("click"); await flushPromises();
  const dialog = page.getComponent(NumericCreateDialog);
  expect(dialog.find("button[type=submit]").attributes("disabled")).toBeDefined();
  const pending = fixture(); pending.assets[0] = { ...pending.assets[0]!, input: "00B1B104:41E1C000:72B5FD9C", core: null, reason: "mappingPending", fields: [] };
  vi.mocked(command).mockResolvedValueOnce(pending);
  await dialog.get("input.mono").setValue("00b1b104:41e1c000:72b5fd9c"); await dialog.get("form").trigger("submit"); await flushPromises();
  expect(page.findComponent(NumericCreateDialog).exists()).toBe(false);
  expect(page.text()).toContain(i18n.global.t("numericStudio.reasons.mappingPending"));
  expect(page.getComponent(NumericAssetEditor).findAll("input")).toHaveLength(0);
  expect(command).toHaveBeenLastCalledWith("code_flow", { request: { project: "Numeric", action: "numeric-asset-add", payload: { documentRevision: null, tgi: "00B1B104:41E1C000:72B5FD9C", name: "" } } });
  page.unmount();
});
it("saves only asset drafts, restores original values and updates mounted language", async () => {
  vi.mocked(command).mockResolvedValueOnce(fixture()); const page = view(); await flushPromises();
  expect(page.findAll(".numeric-card")).toHaveLength(1); await page.get(".numeric-card").trigger("click");
  await page.getComponent(NumericAssetEditor).get("input[type=number]").setValue("125");
  const saved = fixture(); saved.documentRevision = "revision-2"; saved.assets[0]!.edits = { constructionCost: 125 };
  vi.mocked(command).mockResolvedValueOnce(structuredClone(saved));
  expect(await page.vm.save()).toBe(true);
  expect(command).toHaveBeenLastCalledWith("code_flow", { request: { project: "Numeric", action: "numeric-project-save", payload: { documentRevision: "revision-1", assets: [{ id: "asset-1", name: "Test building", edits: { constructionCost: 125 } }] } } });
  i18n.global.locale.value = "en-US"; await flushPromises(); expect(page.text()).toContain("Construction cost");
  await page.getComponent(NumericAssetEditor).findAll("button").find(button => button.text() === "Restore")!.trigger("click");
  expect(page.getComponent(NumericAssetEditor).get("input[type=number]").element).toHaveProperty("value", "100");
  page.unmount();
  vi.mocked(command).mockResolvedValueOnce(saved); const reopened = view(); await flushPromises(); await reopened.get(".numeric-card").trigger("click");
  expect(reopened.getComponent(NumericAssetEditor).get("input[type=number]").element).toHaveProperty("value", "125"); reopened.unmount();
});
it("blocks invalid writes and preserves drafts after revision conflict", async () => {
  vi.mocked(command).mockResolvedValueOnce(fixture()); const page = view(); await flushPromises(); await page.get(".numeric-card").trigger("click");
  await page.getComponent(NumericAssetEditor).get("input[type=number]").setValue("-1"); expect(await page.vm.save()).toBe(false); expect(command).toHaveBeenCalledTimes(1);
  await page.getComponent(NumericAssetEditor).get("input[type=number]").setValue("125"); vi.mocked(command).mockRejectedValueOnce(new Error("numericStudio.errors.changed"));
  expect(await page.vm.save()).toBe(false); expect(page.text()).toContain(i18n.global.t("numericStudio.errors.changed"));
  expect(page.getComponent(NumericAssetEditor).get("input[type=number]").element).toHaveProperty("value", "125"); page.unmount();
});
it("does not overwrite after load failure and rejects malformed or truncated TGIs", async () => {
  vi.mocked(command).mockRejectedValueOnce(new Error("read failed")); const page = view(); await flushPromises(); expect(await page.vm.save()).toBe(false); expect(command).toHaveBeenCalledTimes(1); page.unmount();
  for (const invalid of ["", "00B1B104:1:1", "00B1B104:00000000:100000000", "FFFFFFFF:00000000:00000001"]) expect(canonicalTgi(invalid)).toBeNull();
  expect(canonicalTgi(` ${tgi.toLowerCase()} `)).toBe(tgi);
});

it("reuses the existing shift editor with exact source slot sizes and no default writeback", async () => {
  const source = fixture();
  source.assets[0]!.fields.push(...[0, 0, 2, 9, 3, 0, 4, 0].map((original, i) => ({ id: `shift${i}`, group: "labor", hash: 0x0d00853a + i, original, owner: tgi, minimum: 0, maximum: 100000, step: 1 })));
  vi.mocked(command).mockResolvedValueOnce(source);
  const page = view(); await flushPromises(); await page.get(".numeric-card").trigger("click");
  const slider = page.getComponent(ShiftScheduleSlider);
  expect(slider.props("schedule")).toEqual([0, 0, 2, 9, 3, 0, 4, 0]);
  expect(await page.vm.save()).toBe(true); expect(command).toHaveBeenCalledTimes(1);
  slider.vm.$emit("update:schedule", [0, 0, 2, 8, 3, 0, 4, 0]); await flushPromises();
  const saved = structuredClone(source); saved.assets[0]!.edits = { shift3: 8 }; vi.mocked(command).mockResolvedValueOnce(saved);
  expect(await page.vm.save()).toBe(true);
  expect(vi.mocked(command).mock.calls.at(-1)![1]).toMatchObject({ request: { action: "numeric-project-save", payload: { assets: [{ edits: { shift3: 8 } }] } } });
  page.unmount();
});

it("shows disabled upcoming controls with top-right tags without inventing unknown values or saving them", async () => {
  const source = fixture(); source.assets[0]!.pendingFields = [
    { id: 'waterCapacity', group: 'water', original: 40 },
    { id: 'schoolBusPassengers', group: 'transport', original: null },
  ];
  vi.mocked(command).mockResolvedValueOnce(source);
  const page = view(); await flushPromises(); await page.get('.numeric-card').trigger('click');
  const upcoming = page.findAllComponents(NumericParameterField).filter(field => field.props('pending'));
  expect(upcoming).toHaveLength(2);
  for (const field of upcoming) {
    expect(field.get('input').attributes('disabled')).toBeDefined(); expect(field.get('.upcoming-tag').text()).toBe('敬请期待');
    await field.get('input').trigger('input'); expect(field.emitted('change')).toBeUndefined();
  }
  expect(upcoming[0]!.get('input').element).toHaveProperty('value', '40');
  expect(upcoming[1]!.get('input').element).toHaveProperty('value', '');
  i18n.global.locale.value = 'en-US'; await flushPromises(); expect(upcoming[1]!.get('.upcoming-tag').text()).toBe('Coming soon');
  expect(upcoming[1]!.get('input').attributes('placeholder')).toBe('Unknown');
  expect(await page.vm.save()).toBe(true); expect(command).toHaveBeenCalledTimes(1); page.unmount();
});

it("checks joint workforce edits and refreshes capabilities only after saving a valid draft", async () => {
  const source = fixture();
  source.assets[0]!.fields.push(...['jobsW1', 'jobsW2', 'jobsW3', 'minimumWorkers'].map((id, i) => ({ id, group: 'labor', hash: i, original: [20, 5, 0, 5][i]!, owner: tgi, minimum: i === 3 ? 1 : 0, maximum: 100000, step: 1 })));
  vi.mocked(command).mockResolvedValueOnce(source); const page = view(); await flushPromises(); await page.get('.numeric-card').trigger('click');
  const editor = page.getComponent(NumericAssetEditor);
  editor.vm.$emit('patch', 'jobsW1', 0); editor.vm.$emit('patch', 'jobsW2', 0); await flushPromises(); expect(await page.vm.save()).toBe(false); expect(page.text()).toContain(i18n.global.t('numericStudio.errors.jobs'));
  editor.vm.$emit('patch', 'jobsW1', 10); await flushPromises();
  vi.mocked(command).mockResolvedValueOnce(structuredClone(source)).mockResolvedValueOnce(structuredClone(source));
  editor.vm.$emit('refresh'); await flushPromises();
  expect(vi.mocked(command).mock.calls.at(-2)![1]).toMatchObject({ request: { action: 'numeric-project-save' } });
  expect(vi.mocked(command).mock.calls.at(-1)![1]).toMatchObject({ request: { action: 'numeric-asset-refresh', payload: { id: 'asset-1' } } });
  page.unmount();
});
