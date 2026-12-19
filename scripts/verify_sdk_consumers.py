"""Offline acceptance for staged OpenSCP and Dawn workspaces (SCP-80).

Use only disposable source snapshots and an offline local-registry. No app is
started. Compilation checks the actual application graphs, not feature mocks.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tarfile
import tomllib


def inspect_registry(registry, versions):
    hashes = {}
    for name, version in versions.items():
        key = f"{name}-{version}"
        package = registry / (key + ".crate")
        checksum = hashlib.sha256(package.read_bytes()).hexdigest()
        with tarfile.open(package) as archive:
            manifest = tomllib.loads(archive.extractfile(key + "/Cargo.toml").read().decode())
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
    return {"features": features.split(","), "resolved": resolved, "compiled": compile_app}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stage", type=Path, help="Staging directory under project tmp/")
    parser.add_argument("--graph-only", action="store_true", help="Skip compilation")
    args = parser.parse_args()
    stage = args.stage.resolve(strict=True)
    if not any(p.name == "tmp" and (p.parent / "Cargo.toml").is_file() for p in stage.parents):
        parser.error("Use a project tmp/ subdirectory")
    os.environ.update(TMP=str(stage), TEMP=str(stage), CARGO_NET_OFFLINE="true",
                      CARGO_TARGET_DIR=str(stage / "target"), CARGO_PROFILE_DEV_DEBUG="0")
    os.environ.setdefault("CARGO_BUILD_JOBS", "5")
    versions = {
        "dbpf": "0.12.1", "rw4": "0.12.1", "sc-properties": "0.12.2",
        "scmod": "0.2.3", "sc-launch": "0.1.5", "sc-save": "0.2.2",
        "scmod-install": "0.2.11", "openscp-extension": "0.1.1",
        "openscp-extension-host": "0.1.1", "openscp-sdk": "0.3.13",
    }
    registry = stage / "registry"
    hashes = inspect_registry(registry, versions)
    proof = {"sha256": hashes}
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
