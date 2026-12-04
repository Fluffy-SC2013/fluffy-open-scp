"""Build the Half Coast 31x31 zoning index in a private copy of the pinned r2 game.

The standard game methods remain intact. Their direct callers select the widened
methods only for the active Half Coast index. The extra slot arrays live in a
separate zero-initialized writable section and use the game's slot destructor.
"""
import argparse
import hashlib
from pathlib import Path
import struct

import capstone
from capstone.x86 import X86_OP_IMM, X86_OP_MEM
from keystone import Ks, KS_ARCH_X86, KS_MODE_32
import pefile

from edgewater_stage_native import align, branch

R2 = 'c1ff066b5fb64bb288f4c0b1a29a17f9ef163a72ce10a725b1aa2c2089d0018b'
BASE = 0x400000
REMOVE, POINT, INIT, POLY, ADD, PARCEL = 0x85ad30, 0x85ada0, 0x85b040, 0x85b410, 0x85be50, 0x85c8f0
METHODS = {REMOVE: 0x85ad9e, POINT: 0x85b01c, INIT: 0x85b0b5, POLY: ADD, ADD: PARCEL, PARCEL: 0x85cd44}
EXTERNAL_CALLERS = {
    REMOVE: (0x85d6d7,), POINT: (0x6d97f6, 0x6e2084),
    POLY: (0x6dc958, 0x6e3a86, 0x6e3cc9, 0x6e5387, 0x6e54e0),
    ADD: (0x85cd65,), PARCEL: (0x6dcbf4, 0x6e2b1a),
}
DELTA = (31 * 31 - 7 * 7) * 36
LIMITS = {
    6: (0x85bf94, 0x85bf99, 0x85bfc3, 0x85bfc8, 0x85ca23, 0x85ca68),
    7: (0x85adef, 0x85adfd, 0x85ae2a, 0x85ae2f, 0x85af20, 0x85af60,
        0x85b7c3, 0x85b7c8, 0x85b7ee, 0x85b7f3, 0x85b820, 0x85b825, 0x85b847,
        0x85b84c, 0x85bca0, 0x85bcf4, 0x85c9a1),
    252: (0x85afd5, 0x85bd77, 0x85cc59),
    49: (0x85b08e,),
}


def build(source):
    original = source.read_bytes()
    if hashlib.sha256(original).hexdigest() != R2:
        raise ValueError('expected the validated Half Coast r2 executable')
    pe = pefile.PE(data=original)
    opt = pe.OPTIONAL_HEADER
    code = BASE + opt.SizeOfImage
    shift = code - REMOVE
    owner = code + 0x4000
    grid = owner + 16
    size = 0x720 + DELTA
    payload = bytearray(b'\xcc' * (0x85cd44 - REMOVE))
    decoder = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_32)
    decoder.detail = True
    assembler = Ks(KS_ARCH_X86, KS_MODE_32)
    immediate = {a: (old, new) for old, new in ((6, 30), (7, 31), (252, 1116), (49, 961))
                 for a in LIMITS[old]}
    stride = {0x85bfd9: 'esi,eax', 0x85af45: 'ecx,eax', 0x85bcc5: 'eax,ecx', 0x85ca94: 'ecx,edx'}
    for start, end in METHODS.items():
        data = pe.get_data(start - BASE, end - start)
        decoded = list(decoder.disasm(data, start))
        if sum(i.size for i in decoded) != len(data):
            raise ValueError(f'incomplete method {start:x}')
        for i in decoded:
            raw = bytearray(i.bytes)
            if i.address in immediate:
                old, new = immediate.pop(i.address)
                assert i.operands[-1].imm == old
                raw[i.imm_offset:] = new.to_bytes(i.imm_size, 'little')
            elif i.address in stride:
                assert i.mnemonic == 'lea' and i.operands[-1].mem.scale == 8
                raw = bytes(assembler.asm('imul ' + stride.pop(i.address) + ',32')[0]).ljust(i.size, b'\x90')
            elif i.mnemonic == 'call' and i.operands[0].type == X86_OP_IMM:
                target = i.operands[0].imm
                raw = branch(0xe8, i.address + shift, target + (shift if target in METHODS else 0))
            else:
                for operand in i.operands:
                    if operand.type == X86_OP_MEM and 0x6e4 <= operand.mem.disp <= 0x71c:
                        assert i.disp_size == 4
                        struct.pack_into('<I', raw, i.disp_offset, operand.mem.disp + DELTA)
                    if operand.type == X86_OP_IMM and operand.imm == 0x6e4:
                        assert i.mnemonic == 'add' and i.imm_size == 4
                        struct.pack_into('<I', raw, i.imm_offset, operand.imm + DELTA)
            assert len(raw) == i.size
            offset = i.address - REMOVE
            payload[offset:offset + i.size] = raw
    assert not immediate and not stride

    def routine(asm):
        addr = code + len(payload)
        payload.extend(assembler.asm(asm, addr, as_bytes=True)[0])
        return addr

    # Retire all buckets including the unplaced parcel table before detaching.
    release = routine(f'''
        cmp ecx,[{owner}]
        jne done
        pushad
        mov esi,{grid}
        mov ebx,962
    next_bucket:
        mov ecx,esi
        call 0x6dc550
        add esi,36
        dec ebx
        jnz next_bucket
        xor eax,eax
        mov edi,{grid}
        mov ecx,{size // 4}
        rep stosd
        mov [{owner}],eax
        popad
    done:
        ret
    ''')
    # The native Init still sets all externally observed fields of the owner.
    # Mirror its five arguments into the enlarged instance when the map matches.
    init = routine(f'''
        call {release}
        cmp dword ptr [esp+4],0xc5800000
        jne standard
        cmp dword ptr [esp+8],0xc5800000
        jne standard
        cmp dword ptr [esp+12],0x45800000
        jne standard
        cmp dword ptr [esp+16],0x45800000
        jne standard
        cmp dword ptr [esp+20],0x43800000
        jne standard
        mov eax,[0xfe0444]
        test eax,eax
        jz standard
        mov eax,[eax+0x18]
        test eax,eax
        jz standard
        cmp dword ptr [eax+0x27a20],0xe11f2425
        jne standard
        mov eax,[{owner}]
        test eax,eax
        jnz standard
        mov [{owner}],ecx
        push ecx
        push dword ptr [esp+24]
        push dword ptr [esp+24]
        push dword ptr [esp+24]
        push dword ptr [esp+24]
        push dword ptr [esp+24]
        mov ecx,{grid}
        call {INIT + shift}
        pop ecx
    standard:
        jmp {INIT}
    ''')
    shutdown = routine(f'call {release}; jmp 0x85b0c0')
    destroy = routine(f'mov ecx,[esp+4]; call {release}; jmp 0xa9104e')
    # An oversized temporary parcel takes PolyQuery's early return. Release its
    # temporary handle there too, without touching a previously stored handle.
    oversized = routine(f'''
        cmp byte ptr [esp+0x13],0
        je finish
        push eax
        push ebp
        mov ecx,ebx
        call {REMOVE + shift}
        pop eax
    finish:
        pop edi
        pop esi
        pop ebp
        pop ebx
        add esp,0x70
        ret 12
    ''')
    offset = 0x85c982 - REMOVE
    payload[offset:offset+5] = branch(0xe9, code + offset, oversized)
    redirects = [(0x6f126d, INIT, init)]
    redirects += [(a, 0x85b0c0, shutdown) for a in (0x6d6d1e, 0x6e1c48)]
    redirects += [(a, 0xa9104e, destroy) for a in (0x6de30f, 0x6f47f2)]
    for method, callers in EXTERNAL_CALLERS.items():
        select = routine(f'cmp ecx,[{owner}]; jne stock; mov ecx,{grid}; jmp {method + shift}; stock: jmp {method}')
        redirects += [(a, method, select) for a in callers]
    # At BE9369 the caller holds its resolved F0 type/group at [esp+24/+28]
    # before pushing the three conversion arguments. Inside the callee they
    # are at +34/+38. Use the original decoder and the selected city's F0.
    # The caller forms offset = y*256 + x. Returning four times the F0 row
    # gives y*1024+x without changing the retail decoder for any other group.
    terrain_pixel = routine("""
        cmp dword ptr [esp+0x34],0x03e421f0
        jne stock
        cmp dword ptr [esp+0x38],0xe11f2425
        jne stock
        mov eax,[esp+4]
        movq xmm0,[eax]
        movss xmm1,[0xcf1e50]
        divss xmm1,[0x103d43c]
        shufps xmm1,xmm1,0
        mulps xmm0,xmm1
        movss xmm2,[0xda307c]
        shufps xmm2,xmm2,0
        mulps xmm0,xmm2
        addps xmm0,xmm2
        xorps xmm1,xmm1
        maxps xmm0,xmm1
        movss xmm1,[0xcf1e50]
        shufps xmm1,xmm1,0
        minps xmm0,xmm1
        mov eax,0x447fc000
        movd xmm3,eax
        shufps xmm3,xmm3,0
        mulps xmm0,xmm3
        addps xmm0,xmm2
        cvttps2dq xmm0,xmm0
        movd eax,xmm0
        psrldq xmm0,4
        movd edx,xmm0
        shl edx,2
        mov ecx,[esp+8]
        mov [ecx],eax
        mov ecx,[esp+12]
        mov [ecx],edx
        ret
    stock:
        jmp 0xbec270
    """)
    assert pe.get_data(0xbe937a - BASE, 3) == bytes.fromhex("c1e108")
    redirects.append((0xbe9369, 0xbec270, terrain_pixel))
    if len(payload) > owner - code:
        raise ValueError('zoning method section overlaps storage')
    result = bytearray(original)
    for site, old, new in redirects:
        off = pe.get_offset_from_rva(site - BASE)
        assert result[off:off+5] == branch(0xe8, site, old)
        result[off:off+5] = branch(0xe8, site, new)
    header = pe.sections[-1].get_file_offset() + 40
    assert header + 80 <= opt.SizeOfHeaders and result[header:header+80] == bytes(80)
    raw = align(len(result), opt.FileAlignment)
    disk = align(len(payload), opt.FileAlignment)
    result.extend(bytes(raw - len(result)) + payload + bytes(disk - len(payload)))
    data_size = 16 + size
    for h, name, vs, va, rs, fp, flags in (
        (header, b'.hczone', owner - code, code, disk, raw, 0x60000020),
        (header + 40, b'.hcgrid', data_size, owner, 0, 0, 0xc0000080),
    ):
        struct.pack_into('<8s6I2HI', result, h, name, vs, va-BASE, rs, fp, 0, 0, 0, 0, flags)
    struct.pack_into('<H', result, pe.FILE_HEADER.get_field_absolute_offset('NumberOfSections'), len(pe.sections)+2)
    for name, value in [('SizeOfImage', align(owner-BASE+data_size, opt.SectionAlignment)),
                        ('SizeOfCode', opt.SizeOfCode+disk),
                        ('SizeOfUninitializedData', opt.SizeOfUninitializedData + align(data_size,opt.FileAlignment))]:
        struct.pack_into('<I', result, opt.get_field_absolute_offset(name), value)
    struct.pack_into('<I', result, opt.get_field_absolute_offset('CheckSum'), pefile.PE(data=result).generate_checksum())
    assert pefile.PE(data=result).verify_checksum()
    return result


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('r2', type=Path)
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    data = build(args.r2)
    with args.output.open('xb') as out:
        out.write(data)
    if __import__("os").name == "nt":
        from windows_image_check import verify_image
        verify_image(args.output)
    print(hashlib.sha256(data).hexdigest())
