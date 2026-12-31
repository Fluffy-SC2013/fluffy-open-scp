#!/usr/bin/env python3
"""Run the Tauri lib unit tests from the project's own ``tmp/`` directory.

User directive (2026-12-02): the only scratch/test location is ``<repo>/tmp/``; never
``%TEMP%``. The workspace carries a Windows Low integrity label, so a test exe launched
from inside it (a) cannot start without a Common-Controls 6.0 manifest (``0xc0000139``)
and (b) cannot write to the system temp folder (``拒绝访问``). Everything therefore lives
under ``<repo>/tmp/lib-tests``:

* the test binary is copied there and given the manifest with ``mt.exe``;
* ``TMP``/``TEMP`` for cargo, ``mt.exe`` and the test process point to ``tmp/lib-tests/temp``,
  so ``std::env::temp_dir()`` resolves inside the project.

Usage:
    python scripts/run_lib_tests.py [--release] [--source-dir DIR] -- [libtest args]

``--source-dir`` sets ``OPENSCP_MAP_SOURCE_DIR`` so real-package tests run instead of
silently returning. Everything after ``--`` goes to the test binary, for example
``mod_flow::map_ --include-ignored``.
"""

from __future__ import annotations

import argparse
import glob
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
RUN_DIR = ROOT / "tmp" / "lib-tests"
TEMP_DIR = RUN_DIR / "temp"
TEST_EXE = RUN_DIR / "lib_tests.exe"
MANIFEST = ROOT / "scripts" / "run_lib_tests.manifest"


def find_mt() -> str | None:
    """Newest Windows SDK ``mt.exe``, else whatever is on PATH."""
    kits = Path(os.environ.get("ProgramFiles(x86)", r"C:\Program Files (x86)"))
    candidates = sorted(glob.glob(str(kits / "Windows Kits" / "10" / "bin" / "*" / "x64" / "mt.exe")))
    if candidates:
        return candidates[-1]
    return shutil.which("mt")


def build(profile: str, env: dict[str, str]) -> Path:
    """Compile the lib tests and return cargo's executable path for them."""
    command = [
        "cargo", "test", "--manifest-path", str(ROOT / "src-tauri" / "Cargo.toml"),
        "--lib", "--no-run", "--message-format=json-render-diagnostics",
    ]
    if config := env.get("OPENSCP_INSTALLER_CARGO_CONFIG"):
        command[1:1] = ["--config", str(Path(config).resolve(strict=True))]
    if profile == "release":
        command.append("--release")
    built = subprocess.run(command, cwd=ROOT, env=env, capture_output=True, text=True)
    executables = [
        message["executable"]
        for line in built.stdout.splitlines()
        if line.startswith("{")
        for message in (json.loads(line),)
        if message.get("executable")
    ]
    if built.returncode or not executables:
        sys.stderr.write(built.stderr[-4000:])
        raise SystemExit(f"cargo test --no-run failed (exit {built.returncode})")
    return Path(executables[-1])


def embed_manifest(mt: str, env: dict[str, str]) -> None:
    result = subprocess.run(
        [mt, "-nologo", "-manifest", str(MANIFEST), f"-outputresource:{TEST_EXE};#1"],
        cwd=RUN_DIR, env=env, capture_output=True, text=True,
    )
    if result.returncode:
        sys.stderr.write(result.stdout + result.stderr)
        raise SystemExit("mt.exe could not embed the Common-Controls manifest")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--release", action="store_true", help="build the release profile instead of debug")
    parser.add_argument("--source-dir", help="OPENSCP_MAP_SOURCE_DIR for real-package tests")
    parser.add_argument("test_args", nargs="*", help="arguments for the test binary (put them after --)")
    options = parser.parse_args()

    TEMP_DIR.mkdir(parents=True, exist_ok=True)
    env = dict(os.environ)
    windows_temp = str(TEMP_DIR)
    env["TMP"], env["TEMP"] = windows_temp, windows_temp
    if options.source_dir:
        env["OPENSCP_MAP_SOURCE_DIR"] = str(Path(options.source_dir))

    profile = "release" if options.release else "debug"
    built = build(profile, env)
    shutil.copy2(built, TEST_EXE)
    mt = find_mt()
    if mt is None:
        raise SystemExit("mt.exe not found: install a Windows SDK, or the test exe cannot start")
    embed_manifest(mt, env)

    env["PATH"] = str(ROOT / "target" / profile / "deps") + os.pathsep + env.get("PATH", "")
    print(f"test exe : {TEST_EXE}\nTMP/TEMP : {windows_temp}\nargs     : {' '.join(options.test_args)}", flush=True)
    return subprocess.run([str(TEST_EXE), *options.test_args], cwd=RUN_DIR, env=env).returncode


if __name__ == "__main__":
    sys.exit(main())
