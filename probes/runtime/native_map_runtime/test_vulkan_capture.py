"""Standalone EA84/85 capture experiment on Windows with NVIDIA Vulkan Video.

Run python test_vulkan_capture.py PATH_TO_SKYLINE84.EXE. Requires VS 2022
C++ x86/x64, FFmpeg with h264_vulkan and ffprobe. Only synthetic frames
are used. The experiment does not install anything or read game input.
"""
import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess as sp
from datetime import datetime
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
WORKER_HASH = "7ec0d6882a47e60dbeec6020b04f51db71ebcb26610f26df82665cd14cacf812"


def build(out, worker):
    if hashlib.sha256(worker.read_bytes()).hexdigest() != WORKER_HASH:
        raise ValueError("This experiment uses the Skyline84 worker from EA84 or EA85")
    shutil.copyfile(worker, out / "Skyline84.exe")
    where = Path(os.environ["ProgramFiles(x86)"]) / "Microsoft Visual Studio/Installer/vswhere.exe"
    vs = sp.check_output([str(where), "-latest", "-products", "*", "-requires",
                          "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
                          "-property", "installationPath"], text=True).strip()
    vc = Path(vs) / "VC/Auxiliary/Build"
    if not (vc / "vcvars32.bat").is_file():
        raise RuntimeError("The x86 MSVC toolchain is missing")
    src = HERE / "sdk_capture_test.cpp"
    common = f'cl /nologo /std:c++17 /EHsc /W4 /WX /O2 /MT "{src}" d3d12.lib dxgi.lib'
    for bits, target in [(64, "/Fe:sink.exe"), (32, "d3d9.lib bcrypt.lib user32.lib "
                                                 "/Fe:source.exe /link /LARGEADDRESSAWARE")]:
        script = out / f"build{bits}.cmd"
        script.write_text(f'@echo off\ncall "{vc}/vcvars{bits}.bat" >nul || exit /b 1\n'
                          f'{common} {target}\n', encoding="mbcs")
        sp.run([str(script)], cwd=out, check=True)


def verify(path, video, hud=False):
    raw = sp.check_output(["ffprobe", "-v", "error", "-show_streams", "-count_frames",
                           "-of", "json", str(path)])
    stream, = json.loads(raw)["streams"]
    assert (stream["width"], stream["height"]) == (1920, 1080)
    assert stream["codec_name"] == ("h264" if video else "png")
    if video:
        assert stream["r_frame_rate"] == "60/1" and int(stream["nb_read_frames"]) == 240
        assert abs(float(stream["duration"]) - 4.0) < 0.001
    # Sample the whole stripe. A moving tile covers the first 62 columns
    # of the opening scene even with the overlay off.
    data = sp.check_output(["ffmpeg", "-v", "error", "-i", str(path), "-frames:v", "1",
                            "-vf", "crop=1920:12:0:0,format=rgb24", "-f", "rawvideo", "-"])
    assert len(data) == 1920 * 12 * 3
    bright = sum(data) / len(data)
    assert bright > 235 if hud else 5 < bright < 110
    print(path.name, stream["codec_name"], stream["nb_read_frames"], "frames, HUD", round(bright, 2))


def exercise(out, case):
    folder = out / case
    folder.mkdir()
    env = os.environ.copy()
    for key in ("LIMIT_VA", "FRAGMENT_VA", "STALL_CAPTURE", "SCENE_ONLY"):
        env.pop(key, None)
    env["LIMIT_VA"] = "1"
    if case == "scene":
        env["SCENE_ONLY"] = "1"
    if case == "fragment-stall":
        env.update(FRAGMENT_VA="1", STALL_CAPTURE="1")
    command = [
        "ffmpeg", "-hide_banner", "-loglevel", "warning", "-init_hw_device", "vulkan=vk:NVIDIA",
        "-filter_hw_device", "vk", "-f", "rawvideo", "-pixel_format", "bgra",
        "-video_size", "1920x1080", "-framerate", "60", "-i", "pipe:0", "-an",
        "-vf", "scale=out_color_matrix=bt709:out_range=tv,format=nv12,hwupload",
        "-c:v", "h264_vulkan", "-qp", "17", "-g", "120", "-bf", "0",
        "-colorspace", "bt709", "-color_trc", "bt709", "-color_primaries", "bt709", "test.mp4",
    ]
    stats = folder / "stats.log"
    with (folder / "encoder.log").open("wb") as log, stats.open("wb") as stat:
        encoder = sp.Popen(command, cwd=folder, stdin=sp.PIPE, stderr=log)
        try:
            # The producer starts the sink from its own isolated binary directory.
            source = sp.Popen([str(out / "source.exe")], cwd=folder, env=env,
                              stdout=encoder.stdin, stderr=stat)
            encoder.stdin.close()
            try:
                if source.wait(timeout=50) or encoder.wait(timeout=30):
                    raise RuntimeError(f"Check {stats} and {folder / 'encoder.log'}")
            finally:
                if source.poll() is None:
                    source.kill()
                    source.wait()
        finally:
            if encoder.poll() is None:
                encoder.kill()
                encoder.wait()
    text = stats.read_text(errors="replace")
    print(case, text, flush=True)
    resolved, sent, missed = map(int, re.search(r"skyline=(\d+) sent=(\d+) dropped=(\d+)", text).groups())
    assert resolved > 0 and sent + missed == 240
    assert f"x64 video=240 shots=1 consumed={sent} repeated={missed}" in text
    if case == "fragment-stall":
        # One lost trailing presentation plus backpressure during the stall.
        assert "cannot reserve 8294400 bytes" in text and missed > 1
    verify(folder / "test.mp4", True, case != "scene")
    verify(folder / "frame.png", False)


def main():
    if not __debug__:
        raise RuntimeError("Run with Python assertions enabled")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("worker", type=Path)
    args = parser.parse_args()
    out = ROOT / "tmp" / datetime.now().strftime("capture-%Y%m%d") / datetime.now().strftime("%H%M%S-%f")
    out.mkdir(parents=True)
    os.environ["TEMP"] = os.environ["TMP"] = str(out)
    print(out, flush=True)
    build(out, args.worker)
    for case in ("scene", "low", "fragment-stall"):
        exercise(out, case)


if __name__ == "__main__":
    main()
