"""Exercise the SDK feature and downstream dependency contracts without the app."""
import json
import os
import pathlib
import subprocess
from datetime import date

ROOT = pathlib.Path(__file__).resolve().parents[1]
CONSUMER = ROOT / "crates/openscp-sdk/tests/consumer/Cargo.toml"


def cargo(*args, capture=False):
    result = subprocess.run(
        ["cargo", *args], cwd=ROOT, text=True,
        stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
    )
    if not capture or result.returncode:
        print(result.stdout, end="", flush=True)
    if result.returncode and os.environ.get("GITHUB_ACTIONS") == "true":
        # Make the actual Cargo failure available in check annotations, even
        # where downloading Actions logs requires a separate authentication.
        detail = "\n".join(result.stdout.splitlines()[-80:])[-12000:]
        detail = detail.replace("%", "%25").replace("\r", "%0D").replace("\n", "%0A")
        print(f"::error title=SDK Cargo check failed::{detail}", flush=True)
    result.check_returncode()
    return result.stdout


def main():
    scratch = (ROOT / "tmp" / f"sdk-checks-{date.today():%Y%m%d}").resolve()
    scratch.mkdir(parents=True, exist_ok=True)
    os.environ["TMP"] = os.environ["TEMP"] = str(scratch)
    for features in (None, "", "package", "properties", "rw4",
                     "argscript", "argscript,package,properties", "package,properties", "package,rw4", "properties,rw4",
                     "distribution", "protocol", "distribution,protocol",
                     "save", "save,distribution,protocol", "save,properties", "save-editor",
                     "launch", "save,launch", "save,distribution,protocol,launch", "save-context",
                     "llm", "llm,map,package,properties",
                     "extensions", "extensions,distribution,protocol,save,launch",
                     "extension-host", "extension-host,distribution,protocol,save,launch"):
        options = [] if features is None else ["--no-default-features"]
        if features:
            options += ["--features", features]
        cargo("test", "--locked", "-p", "openscp-sdk", *options)
    cargo("test", "--locked", "-p", "dbpf", "-p", "sc-properties", "-p", "rw4", "-p", "sc-format", "-p", "sc-argscript")
    for package in ("scmod", "sc-protocol", "sc-save", "sc-launch", "scmod-install", "openscp-extension"):
        cargo("test", "--locked", "--manifest-path", str(ROOT / "crates" / package / "Cargo.toml"))
    cargo("test", "--locked", "-p", "openscp-extension-host", "--features", "test-fixtures")
    cargo("test", "--locked", "-p", "sc-map", "--test", "native_8k")
    cargo("test", "--locked", "-p", "openscp-mcp")
    cargo("test", "--locked", "-p", "openscp-sdk", "--no-default-features",
          "--features", "llm-offline", "--doc")
    cargo("test", "--locked", "-p", "openscp-sdk", "--no-default-features",
          "--features", "extensions,launch", "--test", "native_profile")
    cargo("test", "--locked", "-p", "openscp-sdk", "--no-default-features",
          "--features", "ui-fast-installed", "--lib", "ui_fast")
    cargo("test", "--locked", "-p", "openscp-sdk", "--no-default-features",
          "--features", "llm-offline", "--test", "llm", "--test", "offline_tools", "--test", "visual",
          "--test", "build_tools")
    cargo("run", "--manifest-path", str(ROOT / "crates/scmod/tests/consumer/Cargo.toml"))
    cargo("test", "--manifest-path", str(CONSUMER))
    cargo("test", "--manifest-path", str(CONSUMER), "--features", "extensions,extension-api,extension-host,llm")
    cargo("test", "--manifest-path", str(CONSUMER), "--features", "argscript")
    cargo("test", "--locked", "--manifest-path", str(CONSUMER),
          "--features", "llm-offline,native-profile,ui-fast", "--test", "sdk_entries")
    # Inspect normal edges only: sc-properties intentionally uses registry in tests.
    tree = cargo("tree", "--locked", "--manifest-path", str(CONSUMER), "--features",
                 "extensions,extension-api,extension-host,argscript,llm-offline,native-profile,ui-fast",
                 "--edges", "normal", "--prefix", "none", capture=True)
    names = {line.split()[0] for line in tree.splitlines() if line.strip()}
    forbidden = {name for name in names if name.startswith("tauri") or name in {
        "rusqlite", "libsqlite3-sys", "sc-registry", "sc-store", "fluffy-open-scp",
    }}
    if forbidden:
        raise RuntimeError(f"SDK pulled host dependencies: {sorted(forbidden)}")
    print(json.dumps({"sdk_checks": "passed", "normal_dependency_packages": len(names)}))


if __name__ == "__main__":
    main()
