"""Offline six-site surface adaptation prototype; does not install hooks.

Migrate the operations in edgewater_surface_stage/edgewater_control_stage,
resolving addresses from loaded code instead of an executable hash. A runtime
host must enable the flag only for a validated active 8192 m map, and supply
thread-safe hook installation and lifecycle handling before using this plan.
"""
import struct

from capstone import Cs, CS_ARCH_X86, CS_MODE_32
from map_runtime_resolver import masked_matches, rel32, u32


def surface_sites(anchors, read):
    projection, stamp = anchors['projection'], anchors['stamp']
    start = stamp['site']
    # This bounded instruction shape is verified against the retail capture.
    # Reject changed compilers/layouts instead of guessing nearby instructions.
    code = read(start, 0x19b)
    width = list(masked_matches(code,
        '0F 28 C1 F3 0F 5E 44 24 50 F3 0F 11 54 24 18'))
    align = list(masked_matches(code, 'D9 05 ?? ?? ?? ?? D9 1C 24'))
    if len(width) != 1 or len(align) != 2:
        raise ValueError('Missing or ambiguous stamp width/alignment instructions')
    first, second = align
    # Both source alignment axes must call the already resolved projection helper.
    if (code[first+24] != 0xe8 or code[second+12] != 0xe8
            or rel32(code, first+24, start) != projection['helper']
            or rel32(code, second+12, start) != projection['helper']
            or any(u32(code, at+2) != projection['widthAddress'] for at in align)):
        raise ValueError('Stamp alignment helper/constant mismatch')
    rows = [
        ('projectionX', projection['site'], 6, 'd8c0d8c0'),
        ('projectionY', projection['secondSite'], 6, 'd8c0d8c0'),
        ('stampHalf', start, 8, 'f30f58fff30f58ff'),
        ('stampWidth', start+width[0]+3, 6, 'f30f58c0f30f58c0'),
        ('stampAlignX', start+first, 6, 'd8c0d8c0'),
        ('stampAlignY', start+second, 6, 'd8c0d8c0'),
    ]
    decoder = Cs(CS_ARCH_X86, CS_MODE_32)
    result = []
    for name, address, size, scale in rows:
        original = read(address, size)
        instructions = list(decoder.disasm(original, address))
        if len(instructions) != 1 or instructions[0].size != size:
            raise ValueError(f'Incomplete displaced instruction: {name}')
        result.append(dict(name=name, address=address, original=original,
                           scale=bytes.fromhex(scale)))
    return result


def jump(source, target):
    if not 0 <= source <= 0xffffffff or not 0 <= target <= 0xffffffff:
        raise ValueError('Expected x86 addresses')
    return b'\xe9' + struct.pack('<I', (target-source-5) & 0xffffffff)


def build_stub(site, address, active_flag):
    """Replay first so ESP-relative operands see the original stack.

    Only the original destination is changed. PUSHFD/POPFD preserve integer
    flags used by stamp's later JAE. The private flag defaults to zero.
    """
    if not 0x10000 <= active_flag <= 0xfffffffc:
        raise ValueError('Expected a private x86 flag address')
    scale = site['scale']
    body = (site['original'] + b'\x9c\x83\x3d'
            + struct.pack('<I', active_flag) + b'\x01\x75'
            + bytes([len(scale)]) + scale + b'\x9d')
    body += jump(address+len(body), site['address']+len(site['original']))
    return {'address': address, 'body': body,
            'patch': jump(site['address'], address).ljust(len(site['original']), b'\x90')}
