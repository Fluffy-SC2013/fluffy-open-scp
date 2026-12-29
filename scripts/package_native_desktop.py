"""Build a Windows GPUI distribution from Cargo outputs and static application data."""
import argparse
from datetime import date
from hashlib import sha256
import json
import os
from pathlib import Path
import subprocess
import tempfile
from zipfile import ZipFile, ZIP_DEFLATED

ROOT = Path(__file__).resolve().parents[1]
RESOURCES = ROOT / "src-tauri" / "resources"
PACKAGE = "openscp-desktop"


def resources():
    """Use the atlas catalog as the slot inventory. Never ship the user data root."""
    atlas = RESOURCES / "blend-atlas"
    catalog = atlas / "catalog.json"
    packs = json.loads(catalog.read_text(encoding="utf-8"))["packs"]
    if not packs:
        raise ValueError(f"Empty atlas catalog {catalog}")
    yield RESOURCES / "database_main.s3db"
    yield catalog
    for pack in sorted(packs):
        if Path(pack).name != pack or pack in (".", "..", ""):
            raise ValueError(f"Invalid atlas directory {pack!r}")
        for slot in range(1, 6):
            yield atlas / pack / f"slot{slot}.png"


def build(profile):
    flags = ["--locked", "--package", PACKAGE]
    tree = subprocess.check_output(
        ["cargo", "tree", *flags, "--edges", "normal,build", "--prefix", "none"],
        cwd=ROOT, text=True, encoding="utf-8",
    )
    deps = {row.split()[0].lower() for row in tree.splitlines() if row.strip()}
    legacy = sorted(name for name in deps if name.startswith(
        ("tauri", "webview", "webkit", "wry", "tao-", "cef-")) or name == "tao")
    if legacy or not {"gpui", "wgpu"} <= deps:
        raise RuntimeError(f"Unexpected native dependencies {legacy}")
    command = ["cargo"]
    if profile == "dev":
        command += ["--config", 'profile.dev.package."*".opt-level=0']
    command += ["build", *flags, "--profile", profile, "--message-format=json-render-diagnostics"]
    result = subprocess.run(command, cwd=ROOT, check=True, stdout=subprocess.PIPE)
    for row in result.stdout.splitlines():
        event = json.loads(row)
        if (event["reason"] == "compiler-artifact" and event["target"]["name"] == PACKAGE
                and event.get("executable") and "bin" in event["target"]["kind"]):
            return Path(event["executable"])
    raise RuntimeError("Cargo did not produce the native executable")


def package(exe, files, target):
    entries = {"OpenSCP.exe": exe}
    for path in files:
        entries["resources/" + path.relative_to(RESOURCES).as_posix()] = path
    with tempfile.TemporaryDirectory(dir=target.parent) as scratch:
        path = Path(scratch) / target.name
        hashes = {}
        with ZipFile(path, "w", compression=ZIP_DEFLATED, compresslevel=3) as archive:
            for name, source in entries.items():
                data = source.read_bytes()
                hashes[name] = sha256(data).hexdigest()
                archive.writestr(name, data)
            archive.writestr("SHA256SUMS.txt", "".join(
                f"{digest}  {name}\n" for name, digest in hashes.items()))
        with ZipFile(path) as archive:
            for name, expected in hashes.items():
                if sha256(archive.read(name)).hexdigest() != expected:
                    raise ValueError(f"Bad archive entry {name}")
        path.replace(target)
    print(f"{len(entries)} files verified")
    print(f"{hashes['OpenSCP.exe']}  OpenSCP.exe")
    print(f"{sha256(target.read_bytes()).hexdigest()}  {target}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--profile", choices=("dev", "release"), default="release")
    profile = parser.parse_args().profile
    if os.name != "nt":
        parser.error("The native viewport currently requires Windows")
    out = ROOT / "tmp" / f"native-desktop-{date.today():%Y%m%d}"
    out.mkdir(parents=True, exist_ok=True)
    for key in ("TEMP", "TMP", "TMPDIR"):
        os.environ[key] = str(out)
    os.environ.setdefault("CARGO_TARGET_DIR", str(out / "target"))
    files = list(resources())
    for item in files:
        if (not item.is_file() or not item.stat().st_size
                or not item.resolve().is_relative_to(RESOURCES.resolve())):
            raise ValueError(f"Missing or invalid desktop resource {item}")
    version = json.loads((ROOT / "package.json").read_text(encoding="utf-8"))["version"]
    package(build(profile), files, out / f"OpenSCP-{version}-windows-gpui-{profile}.zip")


if __name__ == "__main__":
    main()
