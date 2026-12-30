#!/usr/bin/env python3
"""测试包归档/部署 + 台账登记（AGENTS.md 固化规则的工具化，2026-11-06）。

用法：
  归档:  python scripts/archive_test_package.py archive <包文件名> [--golden "备注"]
         （从 SimCityData 移到 test-archive，自动登记 MANIFEST.md）
  部署:  python scripts/archive_test_package.py deploy <包文件路径>
         （复制到 SimCityData，自动登记 MANIFEST.md 部署记录）
  状态:  python scripts/archive_test_package.py status <包文件名或sha前缀>
         （按文件名或 sha 前缀查台账，回答"哪个包在工作/哪个是坏的"）

关键约束（教训固化）：
- 对拍参照必须先验 SHA-256：部署过的包 ≠ staging 构建产物，永远先对哈希。
- known-working（GOLDEN）包是验收参照，移入 test-archive 时必须标 GOLDEN，
  且禁止同 TGI 重写/覆盖。
"""
import hashlib
import os
import sys
import datetime
import json
import pathlib
import shutil
import uuid

GAME_DATA = r"D:/ea-games/simcity_offline/SimCity：Cites of Tomorrow/SimCityData"
ARCHIVE = r"D:/ea-games/simcity_offline/test-archive"
MANIFEST = os.path.join(ARCHIVE, "MANIFEST.md")


def sha256(path):
    with open(path, "rb") as handle:
        return hashlib.sha256(handle.read()).hexdigest()


def append_manifest(lines):
    with open(MANIFEST, "a", encoding="utf-8") as handle:
        handle.write("\n".join(lines) + "\n")


def cmd_archive(name, golden_note=None):
    src = os.path.join(GAME_DATA, name)
    digest = sha256(src)
    # 归档名恒带哈希前缀、永不覆盖：裸名曾被反复 os.replace 覆盖（丢失 58a11397）。
    stem, ext = os.path.splitext(name)
    dst = os.path.join(ARCHIVE, f"{stem}-{digest[:8]}{ext}")
    if os.path.exists(dst):
        if sha256(dst) != digest:
            raise SystemExit(f"refuse to overwrite {dst}: different content")
        os.remove(src)
    else:
        os.replace(src, dst)
    archived_name = os.path.basename(dst)
    today = datetime.date.today().isoformat()
    status = f"**GOLDEN-known-working**（{golden_note}）" if golden_note else "archived"
    append_manifest([
        "",
        f"| {archived_name} | `{digest[:16]}` | {os.path.getsize(dst):,} | {status} | {today} |",
    ])
    print(f"archived {archived_name} sha256={digest[:16]} status={status}")


def cmd_deploy(path):
    name = os.path.basename(path)
    digest = sha256(path)
    with open(path, "rb") as handle:
        payload = handle.read()
    with open(os.path.join(GAME_DATA, name), "wb") as handle:
        handle.write(payload)
    today = datetime.date.today().isoformat()
    append_manifest([
        "",
        f"| {today} | {name} | `{digest[:16]}` | 部署至 SimCityData |",
    ])
    print(f"deployed {name} sha256={digest[:16]}")


def cmd_status(query):
    for line in open(MANIFEST, encoding="utf-8"):
        if query.lower() in line.lower():
            print(line.rstrip())


def _regular(path):
    info = os.lstat(path)
    if os.path.islink(path) or getattr(info, "st_file_attributes", 0) & 0x400:
        raise ValueError(f"reparse point is not allowed: {path}")
    return info


def _directory(path):
    value = pathlib.Path(os.path.abspath(path))
    for part in [*reversed(value.parents), value]:
        _regular(part)
    if not value.is_dir():
        raise ValueError(f"directory unavailable: {value}")
    return str(value)


def _atomic_json(path, value):
    temp = path + ".new-" + uuid.uuid4().hex
    with open(temp, "x", encoding="utf-8") as handle:
        json.dump(value, handle, ensure_ascii=False)
        handle.flush()
        os.fsync(handle.fileno())
    os.replace(temp, path)


def _normalized(path):
    return os.path.normcase(os.path.abspath(path)).removeprefix("\\\\?\\")


def _install_scmod(plan):
    """Install only the verified package plan; archive and ledger every replacement.

    The caller must confirm disposable-city isolation and preflight game closure.
    Sources are already extracted and hash verified by the native SCMOD reader.
    """
    global GAME_DATA, ARCHIVE, MANIFEST
    GAME_DATA = _directory(plan["directory"])
    ARCHIVE = (ARCHIVE if _normalized(GAME_DATA) ==
               _normalized(r"D:/ea-games/simcity_offline/SimCity：Cites of Tomorrow/SimCityData")
               else os.path.join(os.path.dirname(GAME_DATA), "test-archive"))
    if not os.path.exists(ARCHIVE):
        os.mkdir(ARCHIVE)
    ARCHIVE = _directory(ARCHIVE)
    MANIFEST = os.path.join(ARCHIVE, "MANIFEST.md")
    if os.path.exists(MANIFEST):
        _regular(MANIFEST)
    for item in pathlib.Path(ARCHIVE).glob(".scmod-install-*/transaction.json"):
        if json.loads(item.read_text(encoding="utf-8"))["status"] == "pending":
            raise ValueError(f"installation recovery required: {item}")
    inventory_path = os.path.join(GAME_DATA, ".openscp-installations.json")
    inventory = {}
    if os.path.exists(inventory_path):
        _regular(inventory_path)
        with open(inventory_path, encoding="utf-8") as handle:
            inventory = json.load(handle)
    old_inventory = json.loads(json.dumps(inventory))
    previous = list(inventory.get(plan["id"], {}).get("files", []))
    old_names = {row["name"].casefold() for row in previous}
    for row in plan.get("legacy", []):
        if row["name"].casefold() not in old_names:
            previous.append(row)
            old_names.add(row["name"].casefold())
    desired = plan["files"]
    if not desired:
        raise ValueError("no packages to install")
    def checked_name(row):
        name = row["name"]
        if os.path.basename(name) != name or not name.endswith(".package") or any(c in name for c in "\\/:\x00"):
            raise ValueError("unsafe deployment filename")
        return name
    names = [checked_name(row) for row in desired]
    if len({name.casefold() for name in names}) != len(names):
        raise ValueError("duplicate deployment filenames")
    owned_elsewhere = {row["name"].casefold() for owner, record in inventory.items()
                       if owner != plan["id"] for row in record.get("files", [])}
    if any(name.casefold() in owned_elsewhere for name in names):
        raise ValueError("package is owned by another project")
    if any(checked_name(row).casefold() in owned_elsewhere for row in previous):
        raise ValueError("legacy package is owned by another project")
    for row in previous:
        name = checked_name(row)
        path = os.path.join(GAME_DATA, name)
        if os.path.exists(path):
            _regular(path)
            if sha256(path) != row["sha256"]:
                raise ValueError(f"installed package modified: {name}")
    for row in desired:
        _regular(row["source"])
        if sha256(row["source"]) != row["sha256"]:
            raise ValueError("source package changed")
        path = os.path.join(GAME_DATA, checked_name(row))
        if os.path.lexists(path):
            _regular(path)
            if sha256(path) != row["sha256"]:
                raise ValueError(f"unmanaged filename conflict: {path}")
    staging = os.path.join(ARCHIVE, ".scmod-install-" + uuid.uuid4().hex)
    os.mkdir(staging)
    transaction_path = os.path.join(staging, "transaction.json")
    old = []
    new = []
    transaction = {"status": "pending", "plan": plan, "old": previous}
    _atomic_json(transaction_path, transaction)
    try:
        for row in desired:
            path = os.path.join(staging, row["name"])
            shutil.copyfile(row["source"], path)
            if sha256(path) != row["sha256"]:
                raise ValueError("staging readback mismatch")
        for row in previous:
            path = os.path.join(GAME_DATA, row["name"])
            if row["name"] not in names and os.path.exists(path):
                digest = sha256(path)
                stem, ext = os.path.splitext(row["name"])
                archived = os.path.join(ARCHIVE, f"{stem}-{digest[:8]}{ext}")
                if os.path.lexists(archived):
                    _regular(archived)
                old.append((path, archived))
                cmd_archive(row["name"])
        for row in desired:
            target = os.path.join(GAME_DATA, row["name"])
            if not os.path.exists(target):
                new.append(target)
                os.replace(os.path.join(staging, row["name"]), target)
                append_manifest(["", f"| {datetime.date.today().isoformat()} | {row['name']} | `{row['sha256']}` | SCMOD deploy {plan['id']} — runtime unverified |"])
            if sha256(target) != row["sha256"]:
                raise ValueError("installed readback mismatch")
        inventory[plan["id"]] = {"archive_sha256": plan["archive_sha256"],
                                  "manifest": plan.get("manifest"),
                                  "source_archive": plan.get("source_archive"),
                                  "installed_at": datetime.datetime.now(datetime.timezone.utc).isoformat(),
                                  "files": [{"name": row["name"], "sha256": row["sha256"]} for row in desired]}
        if len(inventory) > 1000 or len(json.dumps(inventory, ensure_ascii=False).encode("utf-8")) > 16 * 1024 * 1024:
            raise ValueError("installation inventory limit exceeded")
        _atomic_json(inventory_path, inventory)
        transaction["status"] = "committed"
        _atomic_json(transaction_path, transaction)
    except Exception:
        for path in new:
            if os.path.isfile(path):
                os.remove(path)
        for target, archived in old:
            if not os.path.exists(target) and os.path.isfile(archived):
                shutil.copyfile(archived, target)
        _atomic_json(inventory_path, old_inventory)
        transaction["status"] = "rolled-back"
        _atomic_json(transaction_path, transaction)
        append_manifest(["", f"SCMOD install rolled back: {plan['id']}"])
        raise
    return {"directory": GAME_DATA, "installed": names, "archive": ARCHIVE}


def cmd_install_scmod(plan):
    directory = _directory(plan["directory"])
    lock = os.path.join(directory, ".openscp-install.lock")
    with open(lock, "x", encoding="utf-8") as handle:
        handle.write(str(os.getpid()))
    try:
        return _install_scmod(plan)
    finally:
        os.remove(lock)


def retire_scmod_legacy(plan):
    """Archive pre-SDK orphans only. The SDK already owns the live files."""
    global GAME_DATA, ARCHIVE, MANIFEST
    GAME_DATA = _directory(plan["directory"])
    if _normalized(GAME_DATA) != _normalized(r"D:/ea-games/simcity_offline/SimCity：Cites of Tomorrow/SimCityData"):
        ARCHIVE = os.path.join(os.path.dirname(GAME_DATA), "test-archive")
    os.makedirs(ARCHIVE, exist_ok=True)
    ARCHIVE = _directory(ARCHIVE)
    MANIFEST = os.path.join(ARCHIVE, "MANIFEST.md")
    if os.path.lexists(MANIFEST):
        _regular(MANIFEST)
    restore = []
    try:
        for name, expected in plan["legacy"].items():
            if os.path.basename(name) != name or not name.endswith(".package") or any(c in name for c in "\\/:\x00"):
                raise ValueError("unsafe legacy package name")
            path = os.path.join(GAME_DATA, name)
            _regular(path)
            if sha256(path) != expected:
                raise ValueError(f"installed package modified: {name}")
            backup = os.path.join(ARCHIVE, f"{name[:-8]}-{expected[:8]}.package")
            if os.path.lexists(backup):
                _regular(backup)
            restore.append((path, backup))
            cmd_archive(name)
        _atomic_json(os.path.join(GAME_DATA, ".openscp-installations.json"), plan["inventory"])
    except BaseException:
        for path, backup in restore:
            if not os.path.lexists(path) and os.path.isfile(backup):
                shutil.copyfile(backup, path)
        raise


def main():
    if sys.argv[1:] == ["retire-scmod-legacy"]:
        return retire_scmod_legacy(json.load(sys.stdin))
    if len(sys.argv) == 2 and sys.argv[1] == "install-scmod":
        result = cmd_install_scmod(json.load(sys.stdin))
        print(json.dumps(result, ensure_ascii=False))
        return 0
    if len(sys.argv) < 3:
        print(__doc__)
        return 2
    command = sys.argv[1]
    if command == "archive":
        cmd_archive(sys.argv[2], sys.argv[4] if len(sys.argv) > 4 and sys.argv[3] == "--golden" else None)
    elif command == "deploy":
        cmd_deploy(sys.argv[2])
    elif command == "status":
        for name in sys.argv[2:]:
            cmd_status(name)
    else:
        print(__doc__)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
