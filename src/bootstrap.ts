import { startAfterStartupPaint } from "./lib/startup";

startAfterStartupPaint(() => {
  void import("./main").catch((error: unknown) => {
    console.error("OpenSCP startup failed", error);
    const label = document.getElementById("startup-label");
    if (label) {
      label.querySelector('[lang="zh-CN"]')!.textContent = "启动失败，请重新打开应用。";
      label.querySelector('[lang="en-US"]')!.textContent = "Startup failed. Please reopen the app.";
    }
  });
});
