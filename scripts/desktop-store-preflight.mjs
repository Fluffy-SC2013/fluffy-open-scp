import * as fs from "node:fs";
import { join } from "node:path";
import { randomUUID } from "node:crypto";

// Match internal_dirs::windows_data_root without creating a legacy directory.
export function windowsDataRoot(local, legacy, stat = fs.statSync) {
  const hasDatabase = root => stat(join(root, "openscp.db"), { throwIfNoEntry: false });
  if (hasDatabase(local)) return local;
  try {
    return hasDatabase(legacy) ? legacy : local;
  } catch (error) {
    if (error.code === "ENODEV") return local;
    throw error;
  }
}

/** Non-destructive permission check: existing SQLite files are never written. */
export function checkDesktopStoreAccess(root, io = fs) {
  for (const suffix of ["", "-wal", "-shm"]) {
    const path = join(root, "openscp.db" + suffix);
    if (!io.existsSync(path)) continue;
    let handle;
    try {
      handle = io.openSync(path, "r+");
    } catch (cause) {
      throw new Error("无法以读写方式打开 " + path, {cause});
    } finally {
      if (handle !== undefined) io.closeSync(handle);
    }
  }
  const probe = join(root, ".openscp-write-check-" + randomUUID() + ".tmp");
  let handle, created = false;
  try {
    handle = io.openSync(probe, "wx");
    created = true;
    io.closeSync(handle);
    handle = undefined;
    io.unlinkSync(probe);
    created = false;
  } catch (cause) {
    throw new Error("数据库目录无法创建或清理 SQLite 辅助文件：" + root, {cause});
  } finally {
    if (handle !== undefined) io.closeSync(handle);
    if (created) { try { io.unlinkSync(probe); } catch { /* original error is preserved */ } }
  }
}
/** icacls resolves the mandatory SID to the Windows display language. */
export function hasLowIntegrityLabel(output) {
  return /Mandatory Label[\\/]Low Mandatory Level|S-1-16-4096|强制标签[\\/]低强制级别|强制性标签[\\/]低强制性级别/i.test(output);
}

/** Check directories too: a clean rebuild inherits their mandatory label. */
export function checkDesktopBuildIntegrity(paths, exists, inspect) {
  for (const path of paths) {
    if (!exists(path)) continue;
    const result = inspect(path);
    if (result.status !== 0) throw new Error(`Cannot inspect build integrity: ${path}`);
    if (hasLowIntegrityLabel(result.stdout)) {
      throw new Error(`Low Integrity: ${path}\nRun scripts/repair-desktop-integrity.ps1 from an elevated Windows PowerShell, then rebuild from a normal terminal.`);
    }
  }
}
