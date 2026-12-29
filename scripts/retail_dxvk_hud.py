"""Opt-in retail DXVK HUD. Run while SimCity is closed. Never launch the game."""
import ctypes
import datetime
import hashlib
import os
from pathlib import Path
import subprocess
import sys
import archive_test_package as ledger

ROOT = Path("D:/real-ea/SimCity")
BACKEND = "OpenSCP-d3d9-backend.dll"
CONF = "dxvk.conf"
DXVK = "a55b3977be2d0772acdecab9c8dd77737ca796482cc9153ebd98e4a915bcfa99"
HUD = b"dxvk.hud = devinfo,fps,memory,gpuload,frametimes\r\n"
ZH = (ctypes.windll.kernel32.GetUserDefaultUILanguage() & 1023) == 4


def tr(zh, en):
    return zh if ZH else en


def closed():
    result = subprocess.run(
        ["tasklist.exe", "/FI", "IMAGENAME eq SimCity.exe", "/FO", "CSV", "/NH"],
        check=True, capture_output=True, creationflags=subprocess.CREATE_NO_WINDOW,
    )
    if not result.stdout.strip() or b"simcity.exe" in result.stdout.lower():
        raise RuntimeError(tr("请先关闭 SimCity。", "Close SimCity first."))


def switch(root, enable, work):
    game = root / "SimCity"
    archive = root / "test-archive"
    ledger.GAME_DATA = ledger._directory(game)
    ledger.ARCHIVE = ledger._directory(archive)
    ledger.MANIFEST = str(archive / "MANIFEST.md")
    ledger._regular(ledger.MANIFEST)
    runtime = game / "d3d9.dll"
    before = ledger.sha256(runtime)
    expected = {CONF: hashlib.sha256(HUD).hexdigest(), BACKEND: DXVK}
    closed()
    for name, digest in expected.items():
        path = game / name
        if os.path.lexists(path):
            ledger._regular(path)
            if ledger.sha256(path) != digest:
                raise RuntimeError(tr("保留已有文件，未切换：", "Existing file preserved: ") + name)
    if enable:
        if BACKEND.encode("utf-16-le") not in runtime.read_bytes():
            raise RuntimeError(tr("当前运行库不支持此后端。", "Unsupported runtime."))
        if any(os.getenv(k) for k in ("DXVK_HUD", "DXVK_CONFIG_FILE")):
            raise RuntimeError(tr("已有 DXVK 环境配置。", "DXVK environment override detected."))
        source = archive / "OpenSCP-dxvk-x86-a55b3977.dll"
        ledger._regular(source)
        if ledger.sha256(source) != DXVK:
            raise ValueError(str(source))
        work.mkdir(exist_ok=True, parents=True)
        (work / BACKEND).write_bytes(source.read_bytes())
        (work / CONF).write_bytes(HUD)
    closed()
    added = []
    try:
        for name in (expected if enable else reversed(expected)):
            path = game / name
            if enable and not path.exists():
                if ledger.sha256(work / name) != expected[name]:
                    raise ValueError(name)
                ledger.cmd_deploy(work / name)
                added.append(name)
            elif not enable and path.exists():
                ledger.cmd_archive(name)
            if enable and ledger.sha256(path) != expected[name]:
                raise ValueError(name)
        if ledger.sha256(runtime) != before:
            raise ValueError(str(runtime))
        ledger.append_manifest([
            f"{datetime.date.today()} SimCity/ graphics (not SimCityData) "
            f"DXVK HUD {'on' if enable else 'off'} {expected} d3d9.dll unchanged {before}, pending"
        ])
    except BaseException:
        for name in reversed(added):
            if ledger.sha256(game / name) == expected[name]:
                ledger.cmd_archive(name)
        raise


if __name__ == "__main__":
    work = Path(__file__).resolve().parents[1] / "tmp" / "dxvk-hud-20261223"
    work.mkdir(parents=True, exist_ok=True)
    os.environ["TEMP"] = os.environ["TMP"] = str(work)
    try:
        if sys.argv[1:] not in (["on"], ["off"]):
            raise ValueError("on | off")
        enable = sys.argv[1] == "on"
        switch(ROOT, enable, work)
        msg = tr("已启用 DXVK 性能面板，下次启动游戏生效。", "DXVK HUD enabled for the next launch.") if enable else tr(
            "已恢复系统 D3D9。", "System D3D9 restored.")
        ctypes.windll.user32.MessageBoxW(None, msg, "SimCity · DXVK", 64)
    except (Exception, SystemExit) as exc:
        ctypes.windll.user32.MessageBoxW(None, str(exc), "SimCity · DXVK", 16)
        sys.exit(1)
