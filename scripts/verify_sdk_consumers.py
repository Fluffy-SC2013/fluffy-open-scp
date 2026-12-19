"""Offline acceptance for staged OpenSCP and Dawn workspaces (SCP-80).

Use only disposable source snapshots and an offline local-registry. No app is
started. Compilation checks the actual application graphs, not feature mocks.
"""
import argparse
import hashlib
import json
import os
import re
from pathlib import Path
import subprocess
import tarfile
import tomllib


def check_serde(lock, label, *, required=True):
    family = {"serde", "serde_derive", "serde_core"}
    found = {p["name"]: p["version"] for p in lock["package"] if p["name"] in family}
    if required and set(found) != family:
        raise ValueError(f"{label}: incomplete serde family")
    for item in lock["package"]:
        if item["name"] == "pin-project-lite" and item["version"] in {"0.2.17", "0.2.18"}:
            raise ValueError(f"{label}: withdrawn pin-project-lite {item['version']}")
        if item["name"] in family and item["version"] != "1.0.230":
            raise ValueError(f"{label}: unexpected {item['name']} {item['version']}")
    return found


def check_runtime_pins(legacy, candidate):
    """Compare actual contract/digest pairs, excluding source test fixtures."""
    def pins(source, pattern):
        source = source.split("#[cfg(test)]")[0]
        constants = dict(re.findall(r'const (\w+SHA256): &str =\s*"([a-f0-9]{64})"', source))
        pairs = re.findall(pattern, source)
        result = {contract: constants[symbol] for contract, symbol in pairs}
        if len(pairs) != 8 or len(result) != 8 or len(set(result.values())) != 8:
            raise ValueError("Expected eight distinct runtime bindings")
        return result

    existing = pins(legacy, r'Some\("(openscp\.native-8k/[^"]+)"\)\s*=>\s*(\w+SHA256)')
    proposed = pins(candidate, r'"(openscp\.native-8k/[^"]+)"\.into\(\),\s*(\w+SHA256)\.into\(\)')
    if existing != proposed:
        raise ValueError("Runtime pin drift from the OpenSCP installer")
    return proposed


def inspect_registry(registry, versions):
    hashes = {}
    for name, version in versions.items():
        key = f"{name}-{version}"
        package = registry / (key + ".crate")
        checksum = hashlib.sha256(package.read_bytes()).hexdigest()
        with tarfile.open(package) as archive:
            manifest = tomllib.loads(archive.extractfile(key + "/Cargo.toml").read().decode())
            lock = tomllib.loads(archive.extractfile(key + "/Cargo.lock").read().decode())
            check_serde(lock, key, required=False)
            if any("cooperative_host" in m.name or m.name.lower().endswith((".dll", ".exe"))
                   for m in archive):
                raise ValueError(f"Unexpected executable or probe in {key}")
        if (manifest["package"]["name"], manifest["package"]["version"]) != (name, version):
            raise ValueError(f"Wrong archive identity for {key}")
        for dep, spec in manifest.get("dependencies", {}).items():
            if "path" in spec or (dep in versions and spec["version"] != "=" + versions[dep]):
                raise ValueError(f"Unexpected dependency in {key}: {dep}")
        hashes[name] = checksum
    return hashes


def verify(workspace, registry, versions, hashes, app, features, *, compile_app):
    config = ['--config', 'source.crates-io.replace-with="offline"',
              '--config', f'source.offline.local-registry="{registry.as_posix()}"']

    def cargo(*args):
        return subprocess.run(
            ["cargo", *config, *args, "--frozen"], cwd=workspace, check=True,
            stdout=subprocess.PIPE, encoding="utf-8",
        ).stdout

    tree = cargo("tree", "-p", app, "-e", "normal", "--prefix", "none", "--format", "{p}|{f}")
    rows = {line.removesuffix(" (*)") for line in tree.splitlines()}
    version = versions["openscp-sdk"]
    if f"openscp-sdk v{version}|{features}" not in rows:
        raise ValueError(f"{app}: wrong SDK source, version or enabled features")
    if app == "fluffy-open-scp" and not any(
        row.startswith("openscp-sdk v0.1.2 (") and row.endswith("|package,properties")
        for row in rows
    ):
        raise ValueError("Missing existing local building SDK")
    lock = tomllib.loads((workspace / "Cargo.lock").read_text(encoding="utf-8"))
    serde = check_serde(lock, app)
    resolved = {}
    for name, v in versions.items():
        if not any(row.startswith(f"{name} v{v}|") for row in rows):
            if name in {"openscp-extension", "openscp-extension-host"}:
                continue
            raise ValueError(f"{app}: missing registry dependency {name} {v}")
        matches = [p for p in lock["package"] if p["name"] == name and
                   p["version"] == v and p.get("source", "").startswith("registry+")]
        if len(matches) != 1 or matches[0]["checksum"] != hashes[name]:
            raise ValueError(f"{app}: lock does not match archive {name} {v}")
        resolved[name] = v
    if compile_app:
        cargo("check", "-p", app)
        if app == "dawn":
            cargo("check", "-p", "dawn-sdk", "--tests")
    return {"serde": serde, "features": features.split(","), "resolved": resolved, "compiled": compile_app}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stage", type=Path, help="Staging directory under project tmp/")
    parser.add_argument("--graph-only", action="store_true", help="Skip compilation")
    parser.add_argument("--target-dir", type=Path, help="Reuse a Cargo target inside project tmp/")
    args = parser.parse_args()
    stage = args.stage.resolve(strict=True)
    if not any(p.name == "tmp" and (p.parent / "Cargo.toml").is_file() for p in stage.parents):
        parser.error("Use a project tmp/ subdirectory")
    target = (args.target_dir or stage / "target").resolve()
    if not target.is_relative_to(stage.parent) or target == stage.parent:
        parser.error("Keep the Cargo target inside project tmp/")
    os.environ.update(TMP=str(stage), TEMP=str(stage), CARGO_NET_OFFLINE="true",
                      CARGO_TARGET_DIR=str(target), CARGO_PROFILE_DEV_DEBUG="0")
    os.environ.setdefault("CARGO_BUILD_JOBS", "5")
    versions = {
        "dbpf": "0.12.1", "rw4": "0.12.1", "sc-properties": "0.12.2",
        "scmod": "0.2.3", "sc-launch": "0.1.5", "sc-save": "0.2.2",
        "scmod-install": "0.2.11", "openscp-extension": "0.1.1",
        "openscp-extension-host": "0.1.1", "openscp-sdk": "0.3.13",
    }
    registry = stage / "registry"
    hashes = inspect_registry(registry, versions)
    old = stage / "openscp-next/crates/scmod-install/src/native_8k.rs"
    installer = "scmod-install-" + versions["scmod-install"]
    with tarfile.open(registry / (installer + ".crate")) as archive:
        candidate = archive.extractfile(installer + "/src/native_8k.rs").read().decode()
    pins = check_runtime_pins(old.read_text(encoding="utf-8"), candidate)
    proof = {"sha256": hashes, "runtime_pins": pins}
    for name, app, features in [
        ("openscp-next", "fluffy-open-scp", "distribution,save"),
        ("dawn-next", "dawn",
         "distribution,launch,package,properties,restoration,rw4,save,save-context,save-visualization,visual"),
    ]:
        proof[app] = verify(stage / name, registry, versions, hashes, app, features,
                            compile_app=not args.graph_only)
    print(json.dumps(proof, indent=2))


if __name__ == "__main__":
    main()
