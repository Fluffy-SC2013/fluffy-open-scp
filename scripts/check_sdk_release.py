"""Validate a coordinated SDK release from Cargo's staged registry, without uploading."""
from datetime import date
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parents[1]
CRATES = ROOT / "crates"
PACKAGES = (
    "dbpf", "rw4", "sc-properties", "sc-map", "openscp-extension",
    "openscp-extension-host", "sc-launch", "sc-save", "scmod-install", "openscp-sdk",
)


def load(path):
    return tomllib.loads(path.read_text(encoding="utf-8"))


def check_archive(archive, versions):
    key = archive.stem
    with tarfile.open(archive) as package:
        if any(m.name.lower().endswith((".dll", ".exe")) or "cooperative_host" in m.name
               for m in package):
            raise ValueError(f"Unexpected executable or probe in {key}")
        manifest = tomllib.loads(package.extractfile(key + "/Cargo.toml").read().decode())
        for dep, spec in manifest.get("dependencies", {}).items():
            if "path" in spec or (dep in versions and spec["version"] != "=" + versions[dep]):
                raise ValueError(f"Invalid dependency in {key}: {dep}")
    return hashlib.sha256(archive.read_bytes()).hexdigest()


def main():
    scratch = ROOT / "tmp" / f"sdk-release-{date.today():%Y%m%d}"
    scratch.mkdir(parents=True, exist_ok=True)
    stage = Path(tempfile.mkdtemp(prefix="check-", dir=scratch))
    os.environ.update(TMP=str(stage), TEMP=str(stage))
    os.environ.setdefault("CARGO_TARGET_DIR", str(scratch / "target"))
    versions = {p: load(CRATES / p / "Cargo.toml")["package"]["version"] for p in PACKAGES}
    # Multi-package resolution puts unpublished dependencies in a local index.
    # Verify all archives together below, including non-default SDK features.
    subprocess.run(["cargo", "package", "--locked", "--registry", "crates-io",
                    "--target-dir", str(stage), "--no-verify",
                    *(arg for name in PACKAGES for arg in ("-p", name))],
                   cwd=ROOT, check=True)
    registry = stage / "package/tmp-registry"
    hashes = {}
    for name, version in versions.items():
        archive = stage / f"package/{name}-{version}.crate"
        hashes[name] = check_archive(archive, versions)

    # Give this consumer only registry dependencies. Never patch to the source
    # checkout, which could hide missing files or unpublishable dependency pins.
    fixture = CRATES / "openscp-sdk/tests/consumer"
    consumer = stage / "consumer"
    (consumer / "tests").mkdir(parents=True)
    shutil.copyfile(fixture / "tests/sdk_entries.rs", consumer / "tests/sdk_entries.rs")
    manifest = (fixture / "Cargo.toml").read_text(encoding="utf-8").split("[[example]]")[0]
    manifest = manifest.replace('path = "../..", ', "default-features = false, ")
    if "path" in tomllib.loads(manifest)["dependencies"]["openscp-sdk"]:
        raise ValueError("Consumer must resolve openscp-sdk from the staged registry")
    patches = "".join(f'{p} = {{ version = "={v}", registry = "stage" }}\n'
                      for p, v in versions.items())
    (consumer / "Cargo.toml").write_text(manifest + "\n[patch.crates-io]\n" + patches, encoding="utf-8")
    (consumer / "stage.toml").write_text(
        f'[registries.stage]\nindex = "{registry.as_uri()}"\n'
        f'[source.stage]\nregistry = "{registry.as_uri()}"\nreplace-with = "local"\n'
        f'[source.local]\nlocal-registry = "{registry.as_posix()}"\n', encoding="utf-8")
    cargo = ["cargo", "--config", "stage.toml"]
    subprocess.run([*cargo, "generate-lockfile"], cwd=consumer, check=True)
    lock = load(consumer / "Cargo.lock")
    for name, version in versions.items():
        entries = [p for p in lock["package"] if p["name"] == name]
        if (len(entries) != 1 or entries[0]["version"] != version
                or not entries[0].get("source", "").startswith("registry+file:")
                or entries[0].get("checksum") != hashes[name]):
            raise ValueError(f"Consumer did not resolve {name} {version} from the archive")
    for features in ("llm", "native-profile", "llm-offline,native-profile,ui-fast"):
        subprocess.run([*cargo, "test", "--locked", "--features", features,
                        "--test", "sdk_entries"], cwd=consumer, check=True)
    report = stage / "package/SHA256SUMS"
    report.write_text("".join(f"{hashes[n]}  {n}-{v}.crate\n" for n, v in versions.items()),
                      encoding="utf-8")
    print(f"Verified {len(versions)} SDK packages. Checksums in {report}")


if __name__ == "__main__":
    main()
