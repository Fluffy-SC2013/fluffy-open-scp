import { invoke, isTauri } from "@tauri-apps/api/core";

// A hidden WebView2 can suspend frame callbacks. In that case reveal the
// document first, then give the visible compositor a turn before importing Vue.
export function paintOpportunity(timeout: number) {
  return new Promise<void>((resolve) => {
    let frame: number;
    const finish = () => {
      clearTimeout(timer);
      cancelAnimationFrame(frame);
      resolve();
    };
    const timer = window.setTimeout(finish, timeout);
    frame = requestAnimationFrame(() => {
      frame = requestAnimationFrame(finish);
    });
  });
}

async function start() {
  await paintOpportunity(150);
  if (isTauri()) {
    try {
      await invoke("reveal_startup");
    } catch (error) {
      // The native page-load watchdog also reveals the window on IPC failure.
      console.error(error);
    }
    await paintOpportunity(250);
  }
  try {
    await import("./main");
  } catch (error) {
    console.error(error);
    document.getElementById("app-startup")?.classList.add("is-failed");
  }
}
void start();
