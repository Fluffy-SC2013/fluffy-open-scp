"""Build a Windows GPUI distribution from Cargo outputs and static application data."""
import argparse
from datetime import date
from hashlib import sha256
import json
import os
from pathlib import Path
from shutil import which
import subprocess
import tempfile
from zipfile import ZipFile, ZIP_DEFLATED

ROOT = Path(__file__).resolve().parents[1]
RESOURCES = ROOT / "src-tauri" / "resources"
PACKAGE = "openscp-desktop"
# The off-screen building panel runs the original scripts using the Windows
# COM interface. This does not change the GPUI application shell.
PANEL_COM = {"webview2-com", "webview2-com-macros", "webview2-com-sys"}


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


def build_binaries(profile, msi):
    flags = ["--locked", "--package", PACKAGE]
    cargo = ["cargo"]
    if config := os.environ.get("OPENSCP_INSTALLER_CARGO_CONFIG"):
        cargo.extend(["--config", str(Path(config).resolve(strict=True))])
    tree = subprocess.check_output(
        [*cargo, "tree", *flags, "--edges", "normal,build", "--prefix", "none"],
        cwd=ROOT, text=True, encoding="utf-8",
    )
    deps = {row.split()[0].lower() for row in tree.splitlines() if row.strip()}
    legacy = sorted(name for name in deps - PANEL_COM if name.startswith(
        ("tauri", "webview", "webkit", "wry", "tao-", "cef-")) or name == "tao")
    if legacy or not {"gpui", "wgpu"} <= deps:
        raise RuntimeError(f"Unexpected native dependencies {legacy}")
    command = cargo.copy()
    if profile == "dev":
        command += [
            "--config", 'profile.dev.package."*".opt-level=0',
            # A packaged build is launched from Explorer. Keep cargo run's
            # console for local development, never for the delivered app.
            "--config", 'profile.dev.package.openscp-desktop.debug-assertions=false',
        ]
    binaries = {PACKAGE}
    if msi:
        flags += ["-p", "openscp-app", "--bin", PACKAGE, "--bin", "openscp-build-native"]
        binaries.add("openscp-build-native")
    command += ["build", *flags, "--profile", profile, "--message-format=json-render-diagnostics"]
    result = subprocess.run(command, cwd=ROOT, check=True, stdout=subprocess.PIPE)
    outputs = {}
    for row in result.stdout.splitlines():
        event = json.loads(row)
        if (event["reason"] == "compiler-artifact" and event["target"]["name"] in binaries
                and event.get("executable") and "bin" in event["target"]["kind"]):
            outputs[event["target"]["name"]] = Path(event["executable"])
    if binaries != outputs.keys():
        raise RuntimeError(f"Missing native binaries: {binaries - outputs.keys()}")
    return outputs


def build(profile):
    return build_binaries(profile, False)[PACKAGE]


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


def publish(exe, files, scratch):
    """Install one verified desktop build, then retire superseded deliveries."""
    target = ROOT / "target"
    target.mkdir(exist_ok=True)
    if target.resolve() != target:
        raise ValueError("Desktop delivery directory must be inside the repository")
    with tempfile.TemporaryDirectory(dir=scratch) as staging:
        bundle = Path(staging) / "OpenSCP.zip"
        package(exe, files, bundle)
        with ZipFile(bundle) as archive:
            manifest = archive.read("SHA256SUMS.txt")
            directory = target / f"OpenSCP-GPUI-{sha256(manifest).hexdigest()[:8]}"
            if directory.exists():
                if directory.resolve() != directory or (directory / "SHA256SUMS.txt").read_bytes() != manifest:
                    raise ValueError(f"Unexpected existing directory {directory}")
            else:
                directory.mkdir()
                # Create files on the destination volume. Moving the scratch
                # directory would also move its low mandatory integrity label.
                for line in manifest.decode("utf-8").splitlines():
                    digest, name = line.split("  ", 1)
                    path = directory / name
                    if not path.resolve().is_relative_to(directory):
                        raise ValueError(f"Invalid desktop resource path {name}")
                    path.parent.mkdir(parents=True, exist_ok=True)
                    with path.open("xb") as stream:
                        stream.write(archive.read(name))
                    if sha256(path.read_bytes()).hexdigest() != digest:
                        raise ValueError(f"Bad desktop delivery {name}")
                with (directory / "SHA256SUMS.txt").open("xb") as stream:
                    stream.write(manifest)
    # This verifies the installed files again, even when reusing a delivery.
    command = [which("pwsh") or "powershell.exe", "-NoProfile", "-NonInteractive", "-File",
               str(ROOT / "scripts" / "Retire-DesktopBuilds.ps1"), "-Keep", directory.name, "-DeferBusy"]
    subprocess.run(command, cwd=ROOT, check=True, creationflags=subprocess.CREATE_NO_WINDOW)
    print(directory / "OpenSCP.exe")
    return directory


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--profile", choices=("dev", "release"), default="release")
    parser.add_argument("--msi", nargs="?", const="en-US", choices=("en-US", "zh-CN"),
                        help="Also build the Windows x64 upgrade installer (default language: en-US)")
    options = parser.parse_args()
    profile = options.profile
    if options.msi and profile != "release":
        parser.error("MSI packaging requires a release build")
    if os.name != "nt":
        parser.error("The native viewport currently requires Windows")
    out = ROOT / "tmp" / f"native-desktop-{date.today():%Y%m%d}"
    out.mkdir(parents=True, exist_ok=True)
    for key in ("TEMP", "TMP", "TMPDIR"):
        os.environ[key] = str(out)
    # Reuse the existing optimized GPUI cache across dates instead of
    # rebuilding all dependencies under a new target directory each day.
    cache = ROOT / "tmp" / "rust-refactor-20261229" / "optimized"
    os.environ.setdefault("CARGO_TARGET_DIR", str(cache))
    files = list(resources())
    for item in files:
        if (not item.is_file() or not item.stat().st_size
                or not item.resolve().is_relative_to(RESOURCES.resolve())):
            raise ValueError(f"Missing or invalid desktop resource {item}")
    outputs = build_binaries(profile, options.msi)
    desktop = publish(outputs[PACKAGE], files, out)
    if options.msi:
        from package_native_msi import package_msi
        package_msi(desktop, outputs["openscp-build-native"], out, options.msi)


if __name__ == "__main__":
    main()
