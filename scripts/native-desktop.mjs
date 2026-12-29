import { mkdirSync } from "node:fs";
import { resolve } from "node:path";
import { spawnSync } from "node:child_process";

// GPUI currently hosts its scene swap chain in a Win32 child window.
if (process.platform !== "win32") {
  await import("./dev-desktop.mjs");
} else {
  const root = resolve(import.meta.dirname, "..");
  const date = new Date().toISOString().slice(0, 10).replaceAll("-", "");
  const scratch = resolve(root, "tmp", "native-desktop-" + date);
  mkdirSync(scratch, { recursive: true });
  const result = spawnSync("cargo", ["run", "--locked", "-p", "openscp-desktop", "--", ...process.argv.slice(2)], {
    cwd: root,
    stdio: "inherit",
    env: { ...process.env, TMP: scratch, TEMP: scratch },
  });
  if (result.error) throw result.error;
  process.exitCode = result.status ?? 1;
}
