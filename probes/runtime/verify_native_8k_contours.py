"""Validate Rust-produced contour candidates with Windows' D3D assembler.

Reads native_8k integration-test outputs. Does not load the game or write an
installation. Usage: python verify_native_8k_contours.py <project/tmp/output>
"""
import ctypes as c
import json
import re
import struct
import sys
from pathlib import Path


def shader_ranges(data):
    word = lambda p: struct.unpack_from('<I', data, p)[0]
    for m in re.finditer(bytes.fromhex('0003fffffeff'), data):
        start = m.start()
        p = start + 4
        while word(p) & 65535 == 65534:
            p += 4 * (1 + (word(p) >> 16))
        if b'contourMap\0' not in data[start:p]:
            continue
        while word(p) != 65535:
            token = word(p)
            p += 4 * (1 + ((token >> 16) if token & 65535 == 65534 else (token >> 24) & 15))
        yield start, p + 4


def blob_bytes(pointer):
    table = c.cast(pointer, c.POINTER(c.POINTER(c.c_void_p))).contents
    address = c.WINFUNCTYPE(c.c_void_p, c.c_void_p)(table[3])(pointer)
    size = c.WINFUNCTYPE(c.c_size_t, c.c_void_p)(table[4])(pointer)
    result = c.string_at(address, size)
    c.WINFUNCTYPE(c.c_ulong, c.c_void_p)(table[2])(pointer)
    return result


def disassemble(dll, data):
    out = c.c_void_p()
    buffer = c.create_string_buffer(data)
    f = dll.D3DDisassemble
    f.argtypes = [c.c_void_p, c.c_size_t, c.c_uint, c.c_char_p, c.POINTER(c.c_void_p)]
    f.restype = c.c_long
    assert f(buffer, len(data), 0, None, c.byref(out)) == 0
    return blob_bytes(out).rstrip(b'\0').decode()


def assemble(dll, text):
    data = text.encode()
    out, error = c.c_void_p(), c.c_void_p()
    f = dll.D3DAssemble
    f.argtypes = [c.c_void_p, c.c_size_t, c.c_char_p, c.c_void_p, c.c_void_p,
                  c.c_uint, c.POINTER(c.c_void_p), c.POINTER(c.c_void_p)]
    f.restype = c.c_long
    buffer = c.create_string_buffer(data)
    result = f(buffer, len(data), None, None, None, 0, c.byref(out), c.byref(error))
    message = blob_bytes(error) if error.value else b''
    assert result == 0, message
    return blob_bytes(out)


def code(text):
    return [s for line in text.splitlines()
            if (s := line.split('//')[0].strip()) and not s.startswith('#')]


def expected(old):
    result = []
    uv = clip = 0
    for line in old:
        result.append(line)
        if line == 'ps_3_0':
            result.append('def c223, 128, 0.5, -64.5, 8')
        elif line == 'mad_pp r0.xy, v0.zwzw, c10, r0.y':
            result[-1:] = ['mov r31.xy, c10', 'mad r31.xy, r31, c223.y, c223.z',
                           'mad_pp r0.xy, v0.zwzw, c223.x, r31']
            uv += 1
        elif re.fullmatch(r'add_pp r0.xy, c\d+\.[xyzw], v1_abs', line):
            result[-1:] = ['mov r31.xy, c10', 'mad_pp r0.xy, r31, -c223.w, v1_abs']
            clip += 1
    assert (uv, clip) == (1, 1)
    return result


def main():
    root = Path(sys.argv[1]).resolve()
    workspace_tmp = Path(__file__).resolve().parents[2] / 'tmp'
    assert root.is_relative_to(workspace_tmp)
    dll = c.WinDLL('d3dcompiler_47.dll')
    checks = []
    for quality in range(4):
        before = (root / f'lz-shader-before-{quality}.bin').read_bytes()
        after = (root / f'lz-shader-{quality}.bin').read_bytes()
        assert after == (root / f'sf-shader-{quality}.bin').read_bytes()
        ranges = list(shader_ranges(before))
        assert len(ranges) == 4
        assert list(shader_ranges(after)) == ranges
        cursor = 0
        for index, (start, end) in enumerate(ranges):
            assert before[cursor:start] == after[cursor:start], 'unrelated shader changed'
            original = disassemble(dll, before[start:end])
            patched = disassemble(dll, after[start:end])
            assert code(patched) == expected(code(original)), 'unexpected instruction change'
            assembled = assemble(dll, patched)
            assert code(disassemble(dll, assembled)) == code(patched)
            (root / f'contour-q{quality}-{index}.asm').write_text(patched)
            checks.append({'quality': quality, 'variant': index, 'assembler': 'passed',
                           'instruction_diff': 'only UV, clip, reserved temporary and constant'})
            cursor = end
        assert before[cursor:] == after[cursor:]
    (root / 'shader-validation.json').write_text(json.dumps(checks, indent=2))
    print('16/16 D3D shader assemblies passed; all unrelated library bytes unchanged; SF/LZ match')


if __name__ == '__main__':
    main()
