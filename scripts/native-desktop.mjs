import { existsSync, mkdirSync } from "node:fs";
import { resolve } from "node:path";
import { spawnSync } from "node:child_process";
import {
  checkDesktopBuildIntegrity,
  checkDesktopStoreAccess,
  windowsDataRoot,
} from "./desktop-store-preflight.mjs";

// The independent wgpu surface currently uses a Win32 child window.
if (process.platform !== "win32") {
  await import("./dev-desktop.mjs");
} else {
  const root = resolve(import.meta.dirname, "..");
  const date = new Date().toISOString().slice(0, 10).replaceAll("-", "");
  const scratch = resolve(root, "tmp", "native-desktop-" + date);
  mkdirSync(scratch, { recursive: true });
  const env = { ...process.env, TMP: scratch, TEMP: scratch, TMPDIR: scratch };
  const target = resolve(root, env.CARGO_TARGET_DIR || "target");
  const exe = resolve(target, "debug", "openscp-desktop.exe");
  const checkIntegrity = () => checkDesktopBuildIntegrity(
    [target, resolve(target, "debug"), exe],
    existsSync,
    path => spawnSync("icacls.exe", [path], { encoding: "utf8", env }),
  );
  // Keep the existing store selection, permission failure and inherited-label
  // rules. A fresh build can inherit a different label from its directory.
  checkIntegrity();
  const store = windowsDataRoot(resolve(env.LOCALAPPDATA, "com.fluffy.openscp"), "D:/openscp");
  mkdirSync(store, { recursive: true });
  checkDesktopStoreAccess(store);
  const run = (tool, args) => {
    const result = spawnSync(tool, args, { cwd: root, stdio: "inherit", env });
    if (result.error) throw result.error;
    if (result.status !== 0) process.exit(result.status ?? 1);
  };
  run("cargo", ["build", "--locked", "-p", "openscp-desktop", "--target-dir", target]);
  checkIntegrity();
  run(exe, process.argv.slice(2));
}
