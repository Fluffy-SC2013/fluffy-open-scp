import { beforeEach, afterEach, expect, it, vi } from "vitest";

const events = vi.hoisted(() => [] as string[]);
vi.mock("@tauri-apps/api/core", () => ({
  isTauri: () => true,
  invoke: async (name: string) => { events.push(name); },
}));
beforeEach(() => {
  vi.doMock("./main", () => {
    events.push("main");
    return {};
  });
});

afterEach(() => {
  events.length = 0;
  vi.useRealTimers();
  vi.unstubAllGlobals();
  vi.doUnmock("./main");
  vi.resetModules();
});

it("gives the splash and visible webview separate paint opportunities before Vue", async () => {
  vi.useFakeTimers();
  await import("./startup");
  expect(events).toEqual([]);
  await vi.advanceTimersByTimeAsync(16);
  expect(events).toEqual([]);
  await vi.advanceTimersByTimeAsync(16);
  expect(events).toEqual(["reveal_startup"]);
  await vi.advanceTimersByTimeAsync(32);
  await vi.dynamicImportSettled();
  expect(events).toEqual(["reveal_startup", "main"]);
  expect(vi.getTimerCount()).toBe(0);
});

it("continues when a hidden WebView2 suspends animation frames", async () => {
  vi.useFakeTimers();
  vi.stubGlobal("requestAnimationFrame", () => 1);
  await import("./startup");
  await vi.advanceTimersByTimeAsync(150);
  expect(events).toEqual(["reveal_startup"]);
  await vi.advanceTimersByTimeAsync(250);
  await vi.dynamicImportSettled();
  expect(events).toEqual(["reveal_startup", "main"]);
});
