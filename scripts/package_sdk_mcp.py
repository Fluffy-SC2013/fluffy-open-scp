"""Build and verify a standalone Windows stdio server. Does not publish or install."""
from datetime import date
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
import tomllib
import zipfile

ROOT = Path(__file__).resolve().parents[1]
MCP = ROOT / "crates/openscp-mcp"
SDK = ROOT / "crates/openscp-sdk"
EXE = "openscp-mcp.exe"
SDK_DOCS = b"https://github.com/Fluffy-SC2013/fluffy-open-scp/blob/dev/native-sdk/crates/openscp-sdk/"


def digest(data):
    return hashlib.sha256(data).hexdigest()


def smoke(exe, config, version):
    args = json.loads(config)["mcpServers"]["openscp"]["args"]
    probe = "openscp_format_probe_v1"
    messages = [
        {"id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-11-25", "capabilities": {},
            "clientInfo": {"name": "openscp-release", "version": version}}},
        {"method": "notifications/initialized"},
        {"id": 2, "method": "tools/list", "params": {}},
        {"id": 3, "method": "tools/call", "params": {
            "name": probe, "arguments": {"prefix": [68, 66, 80, 70]}}},
    ]
    payload = "".join(json.dumps({"jsonrpc": "2.0", **m}) + "\n" for m in messages)
    result = subprocess.run([exe, *args], input=payload, stdout=subprocess.PIPE,
                            encoding="utf-8", check=True, timeout=20, cwd=exe.parent)
    replies = [json.loads(line) for line in result.stdout.splitlines()]
    by_id = {r["id"]: r["result"] for r in replies}
    if (len(replies) != 3 or by_id[1]["serverInfo"]["version"] != version
            or [t["name"] for t in by_id[2]["tools"]] != [probe]
            or by_id[3]["isError"] or by_id[3]["structuredContent"]["format"] != "Dbpf"):
        raise ValueError("MCP version, granted tools or DBPF probe did not match")


def main():
    out = ROOT / "tmp" / f"sdk-mcp-{date.today():%Y%m%d}"
    out.mkdir(parents=True, exist_ok=True)
    os.environ.update(TMP=str(out), TEMP=str(out))
    target = Path(os.environ.setdefault("CARGO_TARGET_DIR", str(out / "target"))).resolve()
    os.environ["CARGO_TARGET_DIR"] = str(target)
    host = subprocess.check_output(["rustc", "--print", "host-tuple"], text=True).strip()
    if host != "x86_64-pc-windows-msvc":
        raise SystemExit("Run on Windows x64 with the MSVC toolchain")
    version = tomllib.loads((MCP / "Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]
    subprocess.run(["cargo", "build", "--locked", "--release", "-p", "openscp-mcp"],
                   cwd=ROOT, check=True)
    name = f"openscp-mcp-{version}-{host}.zip"
    files = {
        EXE: (target / "release" / EXE).read_bytes(),
        "README.md": (MCP / "README.md").read_bytes().replace(
            b"../openscp-sdk/INTERFACES.md", b"INTERFACES.md"),
        "INTERFACES.md": (SDK / "INTERFACES.md").read_bytes().replace(
            b"](native-profile/", b"](" + SDK_DOCS + b"native-profile/").replace(
            b"](README.md#", b"](" + SDK_DOCS + b"README.md#"),
        "mcp.example.json": (MCP / "mcp.example.json").read_bytes(),
        "LICENSE": (SDK / "LICENSE").read_bytes(),
    }
    files["SHA256SUMS"] = "".join(f"{digest(b)}  {n}\n" for n, b in files.items()).encode()
    with tempfile.TemporaryDirectory(dir=out) as folder:
        archive = Path(folder) / name
        with zipfile.ZipFile(archive, "w") as bundle:
            for filename, data in files.items():
                bundle.writestr(zipfile.ZipInfo(filename), data, zipfile.ZIP_DEFLATED)
        with zipfile.ZipFile(archive) as bundle:
            for filename, data in files.items():
                if bundle.read(filename) != data:
                    raise ValueError(f"Failed readback of {filename}")
            exe = Path(bundle.extract(EXE, folder))
            smoke(exe, bundle.read("mcp.example.json"), version)
        checksum = f"{digest(archive.read_bytes())}  {name}\n"
        archive.replace(out / name)
        (out / (name + ".sha256")).write_text(checksum, encoding="utf-8")
    print(f"Verified extracted MCP stdio server in {out}\n{checksum}", end="")


if __name__ == "__main__":
    main()
