"""Build only in a staging tree. Never copy into an installation or start a game."""
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import zipfile

here = Path(__file__).resolve().parent
work = Path(os.environ["TMP"]).resolve() / "live"
work.mkdir(exist_ok=True)
target = "i686-pc-windows-msvc"
os.environ.update(CARGO_TARGET_DIR=str(work / "target"), RUSTFLAGS="-C target-feature=+crt-static")
release = work / "target" / target / "release"
recipe = work.parent.parent / "compat-20261213" / "recipe.h"


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def run(*args, cwd=here):
    subprocess.run(args, cwd=cwd, check=True)


if digest(recipe) != "eddeecfdacdbd06f6d5738d6a23b9e6714c16c841dfda0441d25e96e8b9d149e":
    raise ValueError("R11 recipe mismatch")
cargo = ["cargo", "build", "--offline", "--locked", "--release", "--target", target]
run(*cargo, "--lib")
prefix = "probes/runtime/native_map_runtime"
run("git", "archive", "--format=zip", f"--output={work/'r11.zip'}", "65855023", prefix,
    cwd=here.parents[2])
with zipfile.ZipFile(work / "r11.zip") as archive:
    archive.extractall(work / "r11")
source = work / "r11" / prefix
shutil.copyfile(recipe, source / "recipe.h")
runtime = source / "runtime.cpp"
code = runtime.read_text(encoding="utf8")
for anchor, addition, count in [
    ('#include "map_environments.h"', '''
extern "C" void pilot_start();
extern "C" void pilot_map(unsigned);
extern "C" void pilot_terrain(unsigned);
static void pilot_ready() {
    if(GetEnvironmentVariableW(L"OPENSCP_PILOT_OWNER", nullptr, 0)) {
        for(auto id : mapEnvironments) pilot_map(id);
        pilot_start();
    }
}''', 1),
    ("InterlockedExchange(&bootState, 2);", " pilot_ready();", 2),
    ("environment=knownMap(env)?env:0;", " pilot_terrain(env);", 1),
    ('terrain=nullptr;log("terrain: deactivated");', " pilot_terrain(0);", 1),
]:
    if code.count(anchor) != count:
        raise ValueError(anchor)
    code = code.replace(anchor, anchor + addition)
runtime.write_text(code, encoding="utf8")
vs = subprocess.check_output([
    r"C:\Program Files (x86)\Microsoft Visual Studio\Installer\vswhere.exe",
    "-latest", "-products", "*", "-requires", "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
    "-property", "installationPath"], text=True).strip()
cl = "cl /nologo /std:c++17 /EHsc /W4 /WX /O2 /MT"
(source / "build.cmd").write_text(f'''@echo off
call "{vs}\\VC\\Auxiliary\\Build\\vcvars32.bat" >nul || exit /b 1
{cl} /LD runtime.cpp proxy.cpp "{release / 'openscp_pilot.lib'}" kernel32.lib ntdll.lib userenv.lib ws2_32.lib dbghelp.lib /link /DEF:proxy.def /OUT:d3d9.dll /DYNAMICBASE /NXCOMPAT || exit /b 1
{cl} proxy_smoke.cpp /Fe:proxy-smoke.exe || exit /b 1
proxy-smoke.exe "%CD%\\d3d9.dll"
''', encoding="ascii")
run(os.environ["ComSpec"], "/d", "/c", "build.cmd", cwd=source)
os.environ["PILOT_DLL_SHA256"] = digest(source / "d3d9.dll")
os.environ["OPENSCP_LAB"] = str(work / "OpenSCP-Verify")
run(*cargo, "--bin", "openscp-host-pilot")
run(release / "openscp-host-pilot.exe", "--self-test")
