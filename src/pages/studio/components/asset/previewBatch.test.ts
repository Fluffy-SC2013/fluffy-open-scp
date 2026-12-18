import { expect, it, vi } from "vitest";
import { previewAsset, previewBatch } from "./previewBatch";
import { readLod } from "./lodPreview";
vi.mock("./lodPreview",()=>({readLod:vi.fn(async()=>({})),lodPreview:vi.fn(async()=>({image:"ok"}))}));
it("starts several previews, caps parallel work and stops pending items after navigation",async()=>{
  const started:number[] = [];
  let stopped = false;
  const batch = previewBatch([1,2,3,4,5],async n=>{started.push(n);},()=>stopped);
  expect(started).toEqual([1,2,3]);
  stopped = true;
  await batch;
  expect(started).toHaveLength(3);
});
it("coalesces reads of immutable previews, retries failures and isolates project paths",async()=>{
  const file="a".repeat(64)+".lotm";
  vi.mocked(readLod).mockRejectedValueOnce(new Error("read"));
  await expect(previewAsset("A",file)).rejects.toThrow("read");
  await Promise.all([previewAsset("A",file),previewAsset("A",file),previewAsset("B",file)]);
  expect(readLod).toHaveBeenCalledTimes(3);
});
