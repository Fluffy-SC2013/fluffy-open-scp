"""Emit instruction-layout metadata from the user's local decrypted snapshot.

No game method bodies are embedded. The DLL copies and relocates validated
loaded methods. A different EXE hash is irrelevant; unknown instruction shapes
leave the runtime disabled. Build artifacts stay in the project's tmp folder.
"""
import argparse
from pathlib import Path
import struct
import sys

sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
from capstone import Cs,CS_ARCH_X86,CS_MODE_32,CS_GRP_CALL,CS_GRP_JUMP
from capstone.x86 import X86_OP_IMM,X86_OP_MEM
from audit_map_runtime_snapshot import load_snapshot
from map_runtime_resolver import resolve
from map_runtime_zoning import METHODS,LIMITS,STRIDES,DELTA,relocate


def fingerprint(data):
    value=2166136261
    for byte in data:value=((value^byte)*16777619)&0xffffffff
    return value


def generate(path):
    metadata,sections,read=load_snapshot(path)
    anchors=resolve(sections,read)
    relocate(anchors,read,0x20000000)  # full existing semantic validation
    ctor=anchors['zoning_constructor']['site']
    decoder=Cs(CS_ARCH_X86,CS_MODE_32);decoder.detail=True
    limits={offset:(old,{6:30,7:31,252:1116,49:961}[old]) for old,offsets in LIMITS.items() for offset in offsets}
    methods=[]; masks=[]; operations=[]; entries=[]
    for name,(begin,end,_) in METHODS.items():
        raw=bytearray(read(ctor+begin,end-begin));first_mask=len(masks)
        for i in decoder.disasm(bytes(raw),ctor+begin):
            relative=i.address-ctor
            def mask(offset,width):
                masks.append((relative+offset,width))
                local=relative-begin+offset
                raw[local:local+width]=bytes(width)
            branch=(i.group(CS_GRP_JUMP) or i.group(CS_GRP_CALL)) and i.operands[0].type==X86_OP_IMM
            if branch:
                mask(i.imm_offset,i.imm_size)
                operations.append((relative+i.imm_offset,i.imm_size,3,relative+i.size))
            for operand in i.operands:
                if operand.type==X86_OP_MEM and not operand.mem.base and i.disp_size==4:
                    mask(i.disp_offset,4)
                if (not branch and operand.type==X86_OP_IMM and i.imm_size==4
                    and metadata['module']['base']<=operand.imm<metadata['module']['base']+metadata['module']['size']):
                    mask(i.imm_offset,4)
                if operand.type==X86_OP_MEM and 0x6e4<=operand.mem.disp<=0x71c:
                    operations.append((relative+i.disp_offset,4,1,DELTA))
                if operand.type==X86_OP_IMM and operand.imm==0x6e4:
                    operations.append((relative+i.imm_offset,4,1,DELTA))
            if relative in limits:
                operations.append((relative+i.imm_offset,i.imm_size,0,limits[relative][1]))
            if relative in STRIDES:
                replacement=bytes.fromhex(STRIDES[relative][2]).ljust(i.size,b'\x90')
                for j,byte in enumerate(replacement):operations.append((relative+j,1,0,byte))
        methods.append((begin,end-begin,fingerprint(raw),first_mask,len(masks)-first_mask))
        entries.append((name,begin))
    lines=['// Generated semantic layout; contains no original game function bodies.',
           'struct Mask { int offset; unsigned size; };',
           'struct Method { int offset; unsigned size, digest, firstMask, maskCount; };',
           'struct Operation { int offset; unsigned size, kind; int value; };']
    for typename,name,rows in [('Mask','masks',masks),('Method','methods',methods),('Operation','operations',operations)]:
        lines.append(f'static const {typename} {name}[] = {{')
        lines.extend('  {'+','.join(str(v)+('u' if v>0x7fffffff else '') for v in row)+'},' for row in rows)
        lines.append('};')
    for name,offset in entries:lines.append(f'static const int entry_{name} = {offset};')
    return '\n'.join(lines)+'\n'


if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('snapshot',type=Path);parser.add_argument('output',type=Path)
    args=parser.parse_args()
    root=Path(__file__).resolve().parents[3]/'tmp'
    if not args.output.resolve().is_relative_to(root):parser.error('Output must be inside project tmp/')
    args.output.write_text(generate(args.snapshot),encoding='utf-8')
