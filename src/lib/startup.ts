// This module must stay independent of Vue and the application module graph.
const minimumPresentationMs = 400;

export function startAfterStartupPaint(start: () => void) {
  const paint = () => {
    const ready = () => {
      performance.mark("openscp:startup-painted");
      window.setTimeout(start, 0);
    };
    // WebView2 reveals the window on document load. Frame callbacks alone
    // do not prove content was painted, especially while the window is hidden.
    if (performance.getEntriesByName("first-contentful-paint").length) ready();
    else if (typeof PerformanceObserver !== "undefined" &&
      PerformanceObserver.supportedEntryTypes.includes("paint")) {
      const observer = new PerformanceObserver((list) => {
        if (!list.getEntries().some((entry) => entry.name === "first-contentful-paint")) return;
        observer.disconnect();
        ready();
      });
      observer.observe({ type: "paint", buffered: true });
    } else requestAnimationFrame(() => requestAnimationFrame(ready));
  };
  if (document.readyState === "complete") paint();
  else window.addEventListener("load", paint, { once: true });
}

export function dismissStartup() {
  const splash = document.getElementById("app-startup");
  if (!splash) return;
  const painted = performance.getEntriesByName("openscp:startup-painted")[0];
  const remaining = Math.max(
    0,
    minimumPresentationMs - (performance.now() - (painted?.startTime ?? performance.now())),
  );
  window.setTimeout(() => {
    // Allow the mounted route to paint underneath before the loading screen exits.
    requestAnimationFrame(() => requestAnimationFrame(() => {
      splash.classList.add("is-ready");
      splash.addEventListener("transitionend", () => splash.remove(), { once: true });
      window.setTimeout(() => splash.remove(), 250);
    }));
  }, remaining);
}
