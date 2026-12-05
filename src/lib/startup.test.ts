import { afterEach, expect, it, vi } from "vitest";
import { dismissStartup, startAfterStartupPaint } from "./startup";

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  document.body.innerHTML = "";
});

it("does not load the application until document load and a loading-screen paint", () => {
  vi.useFakeTimers();
  vi.spyOn(document, "readyState", "get").mockReturnValue("loading");
  let notify: (list: { getEntries: () => { name: string }[] }) => void;
  const disconnect = vi.fn();
  const observe = vi.fn();
  vi.spyOn(performance, "getEntriesByName").mockReturnValue([]);
  vi.stubGlobal("PerformanceObserver", class {
    static supportedEntryTypes = ["paint"];
    constructor(callback: typeof notify) { notify = callback; }
    disconnect = disconnect;
    observe = observe;
  });
  const start = vi.fn();
  startAfterStartupPaint(start);
  expect(observe).not.toHaveBeenCalled();
  window.dispatchEvent(new Event("load"));
  expect(observe).toHaveBeenCalledWith({ type: "paint", buffered: true });
  notify!({ getEntries: () => [{ name: "first-paint" }] });
  expect(start).not.toHaveBeenCalled();
  notify!({ getEntries: () => [{ name: "first-contentful-paint" }] });
  expect(disconnect).toHaveBeenCalledOnce();
  expect(start).not.toHaveBeenCalled();
  vi.runOnlyPendingTimers();
  expect(start).toHaveBeenCalledOnce();
});

it("keeps loading readable on a fast route and removes it even without transitionend", () => {
  vi.useFakeTimers();
  document.body.innerHTML = '<div id="app-startup"></div>';
  vi.spyOn(performance, "getEntriesByName").mockReturnValue([{ startTime: 0 } as PerformanceEntry]);
  vi.spyOn(performance, "now").mockReturnValue(100);
  const frames: FrameRequestCallback[] = [];
  vi.stubGlobal("requestAnimationFrame", (callback: FrameRequestCallback) => frames.push(callback));
  dismissStartup();
  vi.advanceTimersByTime(299);
  expect(frames).toHaveLength(0);
  vi.advanceTimersByTime(1);
  frames.shift()!(400);
  expect(document.querySelector(".is-ready")).toBeNull();
  frames.shift()!(416);
  expect(document.querySelector(".is-ready")).not.toBeNull();
  vi.advanceTimersByTime(250);
  expect(document.getElementById("app-startup")).toBeNull();
});
