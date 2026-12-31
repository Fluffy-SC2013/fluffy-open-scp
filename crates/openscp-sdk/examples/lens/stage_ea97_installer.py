"""Build Dawn EA97 with just the SDK map switch fix on its locked installer.

Run in a fresh task directory under OpenSCP tmp. Pass the cached .crate as
the first argument, then use cargo --config <absolute path to ea97.toml>
build --offline --locked with Dawn's usual DAWN_INTERNAL_X86_PAIR.
"""
from hashlib import sha256
from pathlib import Path
import json
import sys
import tarfile


def stage(archive: Path, work: Path) -> None:
    # The registry release predates the SDK's backend=system support.
    expected = "06e72563252ebca2daaaad4943c7a48e539adca202af8537cfa3a6a2ea11228c"
    if sha256(archive.read_bytes()).hexdigest() != expected:
        raise ValueError("Expected the locked scmod-install 0.2.12 archive")
    target = work / "scmod-install-0.2.12"
    target.mkdir()
    with tarfile.open(archive) as crate:
        crate.extractall(work, filter="data")
    path = target / "src/native_8k.rs"
    release = path.read_text(encoding="utf-8")
    sdk = Path(__file__).resolve().parents[3] / "scmod-install/src/native_8k.rs"
    source = sdk.read_text(encoding="utf-8")
    begin = source.index("fn is_safe_backend_setting(")
    end = source.index("#[cfg(test)]", begin)
    old = release.index("// Preserve a developer")
    tests = release.index("#[cfg(test)]", old)
    merged = release[:old] + source[begin:end] + release[tests:]
    if merged.count("fn switch_config(") != 1:
        raise ValueError("Unexpected native_8k switch layout")
    path.write_bytes(merged.encode("utf-8"))
    config = "paths = " + json.dumps([target.as_posix()]) + "\n"
    (work / "ea97.toml").write_text(config, encoding="utf-8")


if __name__ == "__main__":
    stage(Path(sys.argv[1]), Path.cwd())
