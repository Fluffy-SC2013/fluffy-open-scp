"""Rebuild sdk_clouds.inl offline on Windows with Python and D3DCompiler 47."""
import ctypes as ct
import struct
from pathlib import Path


def read_blob(blob):
    ptr = ct.c_void_p
    vtable = ct.cast(blob, ct.POINTER(ct.POINTER(ptr))).contents
    address = ct.WINFUNCTYPE(ptr, ptr)(vtable[3])(blob)
    size = ct.WINFUNCTYPE(ct.c_size_t, ptr)(vtable[4])(blob)
    data = ct.string_at(address, size)
    ct.WINFUNCTYPE(ct.c_ulong, ptr)(vtable[2])(blob)
    return data


def compile_shader(source):
    compiler = ct.WinDLL("d3dcompiler_47.dll").D3DCompile
    code, errors = ct.c_void_p(), ct.c_void_p()
    status = compiler(source, ct.c_size_t(len(source)), None, None, None,
                      b"main", b"ps_3_0", 1 << 15, 0, ct.byref(code), ct.byref(errors))
    if errors:
        print(read_blob(errors).decode())
    if status:
        raise RuntimeError("ps_3_0 compilation failed")
    data = read_blob(code)
    return struct.unpack(f"<{len(data)//4}I", data)


def link(words):
    # The matched native pass owns r0..3 and c0..17. Its depth is already
    # unpacked in r0.x. Redirect COLOR0 to r31 for the final composition.
    if words[0] != 0xffff0300 or words[-1] != 0xffff:
        raise ValueError("expected SM3 pixel shader")
    definitions, body, constants = [], [], {}

    def relocate(token):
        kind = ((token >> 28) & 7) | ((token >> 8) & 24)
        number = token & 2047
        if kind == 0 and number < 27:
            return token + 4
        if kind == 1 and number in (0, 1):
            return token if number == 0 else (token & 0x8fff0000)
        if kind == 2:
            if number in (1, 13, 14, 15, 215):
                return token
            if number in constants:
                return token - number + constants[number]
        if kind == 8 and number == 0:
            return (token & 0x8fff0000) | 31
        raise ValueError(f"unexpected register {token:08x}")

    pos = 1
    while pos < len(words)-1:
        token = words[pos]
        op = token & 65535
        count = (token >> 16) & 32767 if op == 65534 else (token >> 24) & 15
        args = words[pos+1:pos+1+count]
        pos += count+1
        if op in (65534, 31):  # comments, dcl
            continue
        if op == 81:  # def
            number = args[0] & 2047
            constants[number] = 18 + len(constants)
            definitions.extend([token, relocate(args[0]), *args[1:]])
        else:
            body.extend([token, *map(relocate, args)])
    return definitions, body


def generate(source, output, directional):
    prefix = b"#define DIRECTIONAL_SKY 1\n" if directional else b""
    parts = link(compile_shader(prefix + source.read_bytes()))
    # SM3 assembly includes the native atmosphere body, the r1.y NaN guard,
    # two extra MULs, the output MAD, version and END. Never truncate to fit.
    words = 1 + 318 + 4 + 8 + 6 + sum(map(len, parts))
    if words > 2048:
        raise ValueError(f"{output.name} needs {words} words, limit 2048")
    lines = ["// Generated from sdk_clouds.hlsl by compile_clouds.py. Do not edit."]
    for name, words in zip(("cloudConstants", "cloudBody"), parts):
        lines.append("constexpr DWORD " + name + "[]={")
        for offset in range(0, len(words), 8):
            lines.append("    " + "".join(f"0x{x:08x}," for x in words[offset:offset+8]))
        lines.append("};")
        print(name, len(words))
    output.write_bytes(("\n".join(lines)+"\n").encode("ascii"))


def main():
    source = Path(__file__).with_name("sdk_clouds.hlsl")
    generate(source, source.with_suffix(".inl"), False)
    generate(source, source.with_name("sdk_sky.inl"), True)


if __name__ == "__main__":
    main()
