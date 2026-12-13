"""Create a synthetic PE header around verified captured sections for selftest."""
import argparse
from pathlib import Path
import struct
import sys
sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
from audit_map_runtime_snapshot import load_snapshot
from map_runtime_resolver import resolve,masked_matches
from map_runtime_zoning import METHODS
from capstone import Cs,CS_ARCH_X86,CS_MODE_32,CS_GRP_CALL,CS_GRP_JUMP
from capstone.x86 import X86_OP_IMM,X86_OP_MEM

if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('snapshot',type=Path);p.add_argument('output',type=Path)
    args=p.parse_args()
    if not args.output.resolve().is_relative_to(Path(__file__).resolve().parents[3]/'tmp'):p.error('Output must be in tmp/')
    m,sections,read=load_snapshot(args.snapshot)
    data=bytearray(m['module']['size']);data[:2]=b'MZ';struct.pack_into('<I',data,60,0x80)
    data[0x80:0x84]=b'PE\0\0';struct.pack_into('<HH',data,0x84,0x14c,len(m['sections']))
    struct.pack_into('<H',data,0x94,224);struct.pack_into('<H',data,0x98,0x10b)
    struct.pack_into('<I',data,0x98+56,len(data))
    for i,row in enumerate(m['sections']):
        table=0x178+i*40
        struct.pack_into('<8sII',data,table,row['name'].encode(),row['length'],row['rva'])
        struct.pack_into('<I',data,table+36,0x60000020 if row['executable'] else 0x40000040)
        data[row['rva']:row['rva']+row['length']]=read(row['address'],row['length'])
    # Rebase only the known function ranges used by this harness. This avoids
    # attempting to linearly disassemble embedded data elsewhere in .text.
    a=resolve(sections,read);ctor=a['zoning_constructor']['site'];base=m['module']['base'];delta=0x10000000-base
    ranges=[(ctor+s,e-s) for s,e,_ in METHODS.values()]
    ranges += [(ctor,0x5d),(ctor-0x30,0x30),(a['projection']['site'],55),(a['stamp']['site'],0x19b)]
    for start,code in sections:
        ranges += [(start+x,0x46) for x in masked_matches(code,'56 8B F1 8B 86 F8 06 00 00 85 C0 74 0F')]
        for x in masked_matches(code,'E8 ?? ?? ?? ?? 8B 4C 24 48 F3 0F 10 0D ?? ?? ?? ?? C1 E1 08 03 4C 24 18'):
            helper=start+x+5+struct.unpack_from('<i',code,x+1)[0]
            ranges += [(helper,109)]
    decoder=Cs(CS_ARCH_X86,CS_MODE_32);decoder.detail=True
    for address,length in ranges:
        for i in decoder.disasm(read(address,length),address):
            if i.group(CS_GRP_CALL) or i.group(CS_GRP_JUMP):continue
            offsets=set()
            for operand in i.operands:
                if operand.type==X86_OP_MEM and not operand.mem.base and i.disp_size==4 and base<=operand.mem.disp<base+len(data):offsets.add(i.disp_offset)
                if operand.type==X86_OP_IMM and i.imm_size==4 and base<=operand.imm<base+len(data):offsets.add(i.imm_offset)
            for offset in offsets:
                at=i.address-base+offset;value=struct.unpack_from('<I',data,at)[0];struct.pack_into('<I',data,at,value+delta)
    args.output.write_bytes(data)
