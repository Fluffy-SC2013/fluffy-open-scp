import { expect, it, vi } from "vitest";
import { resourceCache } from "./resourceCache";

it("shares in-flight reads and bounds both entries and estimated bytes in LRU order", async () => {
  const cache = resourceCache<string>(10, 2, value => value.length);
  const load = vi.fn(async () => "123");
  await Promise.all(Array.from({length: 16}, () => cache.get("a", load)));
  expect(load).toHaveBeenCalledTimes(1);
  await cache.get("b", load);
  await cache.get("a", load);
  await cache.get("c", load);
  await cache.get("a", load);
  expect(load).toHaveBeenCalledTimes(3);
  await cache.get("b", load);
  expect(load).toHaveBeenCalledTimes(4);
  await cache.get("extra", load);
  await cache.get("extra", load);
  expect(load).toHaveBeenCalledTimes(6);
  await cache.get("bb", load);
  await cache.get("b", load);
  expect(load).toHaveBeenCalledTimes(8);
});

it("does not cache failures or allow late results to replace the new scope", async () => {
  const cache = resourceCache<string>(100, 3, value => value.length);
  let resolve!: (value: string) => void;
  const old = cache.get("a", () => new Promise(done => { resolve = done; }));
  cache.clear();
  await expect(cache.get("a", async () => { throw Error("missing"); })).rejects.toThrow("missing");
  await cache.get("a", async () => "new");
  resolve("old");
  await old;
  expect(await cache.get("a", async () => "unexpected")).toBe("new");
});
