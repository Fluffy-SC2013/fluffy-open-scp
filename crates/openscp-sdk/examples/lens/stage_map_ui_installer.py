"""Stage the pinned 0.2.12 installer for GPUI and Dawn before the next SDK release.

Pass the registry .crate to this script from an empty OpenSCP tmp subdirectory.
Use cargo --config <absolute path to ea97.toml> for both applications.
The paired runtime and native installer use the EA97 contract unchanged.
"""
from pathlib import Path
import sys

from stage_ea97_installer import stage


def stage_map_ui(archive: Path, work: Path) -> None:
    stage(archive, work)
    sdk = Path(__file__).resolve().parents[3] / "scmod-install/src"
    installed = work / "scmod-install-0.2.12/src"
    for name in ("identity.rs", "map_ui.rs", "runtime_native.rs", "lib.rs"):
        (installed / name).write_bytes((sdk / name).read_bytes())


if __name__ == "__main__":
    stage_map_ui(Path(sys.argv[1]), Path.cwd())
