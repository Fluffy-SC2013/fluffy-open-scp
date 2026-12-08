"""Relocate a validated zoning method family into private 31x31 storage.

Offline prototype, not an installed runtime. Contracts migrate the operations
in half_coast_zoning_stage.py; absolute legacy addresses and EXE hashes are not
inputs. Constructor-relative layout is accepted only after instruction checks.
The host still needs owner routing, destruction, and temporary parcel cleanup.
"""
import struct

from capstone import Cs, CS_ARCH_X86, CS_MODE_32, CS_GRP_JUMP, CS_GRP_CALL
from capstone.x86 import X86_OP_IMM, X86_OP_MEM


DELTA = (31*31-7*7)*36
GRID_SIZE = 0x720+DELTA
METHODS = {
    'remove':(-0x3c0,-0x352,1), 'point':(-0x350,-0xd4,3),
    'init':(-0xb0,-0x3b,6), 'polygon':(0x320,0xd60,12),
    'add':(0xd60,0x1800,8), 'parcel':(0x1800,0x1c54,1),
}
LIMITS = {
    6:(0xea4,0xea9,0xed3,0xed8,0x1933,0x1978),
    7:(-0x301,-0x2f3,-0x2c6,-0x2c1,-0x1d0,-0x190,
       0x6d3,0x6d8,0x6fe,0x703,0x730,0x735,0x757,0x75c,0xbb0,0xc04,0x18b1),
    252:(-0x11b,0xc87,0x1b69), 49:(-0x62,),
}
# LEA computes 8*n before an existing subtraction -> 7*n. Replace with
# IMUL 32*n, preserving the following subtraction -> 31*n.
STRIDES = {0xee9:('esi','eax','6bf020'), -0x1ab:('ecx','eax','6bc820'),
           0xbd5:('eax','ecx','6bc120'), 0x19a4:('ecx','edx','6bca20')}


def relocate(anchors, read, destination):
    ctor = anchors['zoning_constructor']['site']
    source = ctor-0x3c0
    length = 0x1c54+0x3c0
    if not 0x10000 <= destination < destination+length <= 0x100000000:
        raise ValueError('Invalid private code allocation')
    if destination < source+length and source < destination+length:
        raise ValueError('Private code must not overlap original methods')
    decoder = Cs(CS_ARCH_X86,CS_MODE_32)
    decoder.detail = True
    decoded = {}
    for name,(start,end,field_count) in METHODS.items():
        data = read(ctor+start,end-start)
        instructions = list(decoder.disasm(data,ctor+start))
        if sum(i.size for i in instructions)!=len(data) or len(data)!=end-start:
            raise ValueError(f'Truncated method: {name}')
        fields = sum(1 for i in instructions for o in i.operands
                     if o.type==X86_OP_MEM and 0x6e4<=o.mem.disp<=0x71c)
        if fields!=field_count:
            raise ValueError(f'Changed zoning object layout: {name}')
        decoded.update((i.address,i) for i in instructions)
    expected = {ctor+offset:(old,{6:30,7:31,252:1116,49:961}[old])
                for old,offsets in LIMITS.items() for offset in offsets}
    strides = {ctor+offset:value for offset,value in STRIDES.items()}
    payload = bytearray(b'\xcc'*length)
    shift = destination-source
    changes = []
    for address,i in decoded.items():
        raw = bytearray(i.bytes)
        if address in expected:
            old,new = expected.pop(address)
            if (i.mnemonic not in ('cmp','mov','add') or i.operands[-1].type!=X86_OP_IMM
                    or i.operands[-1].imm!=old or i.imm_size not in (1,4)):
                raise ValueError(f'Changed zoning limit at {address:#x}')
            raw[i.imm_offset:i.imm_offset+i.imm_size] = new.to_bytes(i.imm_size,'little')
            changes.append({'address':address,'kind':'limit','old':old,'new':new})
        elif address in strides:
            dst,src,replacement = strides.pop(address)
            operand = i.operands[-1]
            if (i.mnemonic!='lea' or operand.type!=X86_OP_MEM
                    or operand.mem.scale!=8 or i.reg_name(operand.mem.index)!=src
                    or operand.mem.base!=0 or operand.mem.disp!=0
                    or i.reg_name(i.operands[0].reg)!=dst):
                raise ValueError(f'Changed zoning stride at {address:#x}')
            raw = bytearray(bytes.fromhex(replacement).ljust(i.size,b'\x90'))
            changes.append({'address':address,'kind':'stride'})
        else:
            for operand in i.operands:
                if operand.type==X86_OP_MEM and 0x6e4<=operand.mem.disp<=0x71c:
                    if i.disp_size!=4:
                        raise ValueError('Expected full-width object displacement')
                    struct.pack_into('<I',raw,i.disp_offset,operand.mem.disp+DELTA)
                if operand.type==X86_OP_IMM and operand.imm==0x6e4:
                    if i.mnemonic!='add' or i.imm_size!=4:
                        raise ValueError('Unexpected unplaced-parcel address operation')
                    struct.pack_into('<I',raw,i.imm_offset,operand.imm+DELTA)
        if (i.group(CS_GRP_JUMP) or i.group(CS_GRP_CALL)) and i.operands[0].type==X86_OP_IMM:
            target = i.operands[0].imm
            if source<=target<source+length:
                if target in decoded:
                    target += shift
                elif (i.mnemonic=='call' and target==ctor+0x280 and
                      read(target,11)==bytes.fromhex('83ec285356578bf98b7704')):
                    # Native slot-vector resize, not a grid method; its layout
                    # is unchanged and its allocator/destructor stay native.
                    pass
                else:
                    raise ValueError(f'Branch into an unrelocated zoning gap: {address:#x} -> {target:#x}')
            displacement = target-(address+shift+i.size)
            try:
                raw[i.imm_offset:i.imm_offset+i.imm_size] = displacement.to_bytes(i.imm_size,'little',signed=True)
            except OverflowError as error:
                raise ValueError('Branch requires instruction expansion') from error
        if len(raw)!=i.size:
            raise ValueError('Instruction size changed')
        payload[address-source:address-source+i.size] = raw
    if expected or strides:
        raise ValueError('Missing zoning patch sites')
    return {'source':source,'destination':destination,'body':bytes(payload),
            'gridSize':GRID_SIZE,'changes':changes,
            'entries':{name:ctor+start+shift for name,(start,_,_) in METHODS.items()},
            'limitations':'Offline only: owner/lifecycle routing and temporary cleanup not installed'}
