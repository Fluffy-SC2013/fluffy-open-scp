"""Run under an x86 MSVC developer prompt in a fresh project tmp directory."""
from pathlib import Path
import argparse
import hashlib
import shutil
import subprocess as sp

HERE = Path(__file__).resolve().parent


def run(*args):
    sp.run([str(x) for x in args], check=True, timeout=90)


def stage(src, recipe, backend):
    if Path.cwd().name == 'SimCity' or any(Path.cwd().iterdir()):
        raise ValueError('use an empty staging directory')
    header = (src / 'contour_device.h').read_text(encoding='utf-8')
    marker = 'static HRESULT WINAPI createDevice('
    slot = 'bind(*output, 107, setShader, originalSet);'
    if header.count(marker) != 1 or header.count(slot) != 1:
        raise ValueError('unrecognized device adapter')
    header = header.replace(marker, '#include "frame_pilot.h"\n' + marker)
    header = header.replace(slot, slot + '\n        pilot::attach(*output);')
    Path('contour_device.h').write_text(header, encoding='utf-8')
    shutil.copyfile(src / 'proxy.cpp', 'proxy.cpp')
    shutil.copyfile(recipe, 'recipe.h')
    shutil.copyfile(backend, 'OpenSCP-dxvk-x86.dll')
    run('rustc', '--edition=2024', '--target=i686-pc-windows-msvc', '--crate-type=lib',
        '--emit=obj', '-Cpanic=abort', '-Copt-level=3', HERE / 'bridge.rs', '-o', 'bridge.obj')
    common = ['cl', '/nologo', '/std:c++17', '/EHsc', '/W4', '/WX', '/MT', '/O2']
    run(*common, '/LD', '/DOPENSCP_GRAPHICS_TEST', '/FIstdio.h', '/FIstddef.h',
        '/I.', '/I'+str(src), '/I'+str(HERE), 'proxy.cpp', HERE / 'stub.cpp',
        'bridge.obj', '/link', '/DEF:'+str(src / 'proxy.def'), '/OUT:probe.dll')
    run(*common, '/wd4191', HERE / 'smoke.cpp', 'user32.lib')
    log = sp.check_output(['smoke.exe', str(Path.cwd() / 'probe.dll')], timeout=25)
    Path('smoke.log').write_bytes(log)
    print(log.decode('ascii', errors='replace'))
    rows = [line.split() for line in log.splitlines() if line.startswith(b'sdk-present-v2 pid=')]
    if len(rows) != 2 or any(b'frames=120' not in r for r in rows) or b'slow_outside=0' in rows[0]:
        raise ValueError('missing intervals or missed injected delay')
    a, b = [dict(field.split(b'=') for field in row[1:]) for row in rows]
    if any(r[b'scenes'] != b'120' or r[b'cpu_samples'] != b'120' for r in (a,b)):
        raise ValueError('incomplete thread or scene coverage')
    if (int(a[b'before_scene']) * 20 < int(a[b'hz']) or
            int(b[b'after_scene']) * 10 < 4 * int(b[b'hz']) or
            int(b[b'outside_cpu_100ns']) < int(a[b'outside_cpu_100ns']) + 1_000_000):
        raise ValueError('sleep or CPU work incorrectly attributed')
    if b'DXVK D3D9 factory created' not in log:
        raise ValueError('DXVK unavailable')
    run(*common, '/LD', '/I.', src / 'runtime.cpp', 'proxy.obj', 'bridge.obj',
        '/link', '/DEF:'+str(src / 'proxy.def'), '/OUT:d3d9.dll', '/DYNAMICBASE', '/NXCOMPAT')
    run('smoke.exe', Path.cwd() / 'd3d9.dll')
    print('sha256', hashlib.sha256(Path('d3d9.dll').read_bytes()).hexdigest())


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ['runtime', 'recipe', 'dxvk']:
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    stage(args.runtime.resolve(), args.recipe.resolve(), args.dxvk.resolve())
