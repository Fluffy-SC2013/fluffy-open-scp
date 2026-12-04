"""Run the retail F0 height reader against the shipped Half Coast height image.

The resource manager supplies a decoded raster; world conversion, row indexing,
pixel reads and height decoding all execute from the selected game executable.
"""
import argparse
from pathlib import Path
import struct

import pefile
from unicorn import Uc, UC_ARCH_X86, UC_MODE_32, UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_ESP, UC_X86_REG_EIP


def check(exe, pixels, fixed):
    pe = pefile.PE(str(exe))
    cpu = Uc(UC_ARCH_X86, UC_MODE_32)
    cpu.mem_map(0, 4096)
    cpu.mem_map(0x400000, pe.OPTIONAL_HEADER.SizeOfImage)
    cpu.mem_write(0x400000, pe.get_memory_mapped_image())
    base=0x2000000
    cpu.mem_map(base,0x400000)
    def put(addr,value):
        cpu.mem_write(addr,struct.pack('<I',value))
    def word(addr):
        return struct.unpack('<I',cpu.mem_read(addr,4))[0]
    stack=base+0x80000
    resource=base+0x1000
    raster=base+0x2000
    terrain=base+0x10000
    table=base+0x50000
    point=base+0x51000
    out=point+16
    stop=base+0x90000
    cpu.mem_write(base+0x100000,pixels)
    cpu.mem_write(terrain+0x27990,b'\x01')
    put(terrain+0x27988,0)
    put(terrain+0x25218,table)
    put(resource,resource+0x100)
    put(resource+0x10c,base+0x3000)
    put(raster,raster+0x100)
    put(raster+0x104,base+0x3100)
    put(raster+0x28,base+0x100000)
    for addr,value in ((0x103d43c,4096.),(0x103d444,2048.),(0x103d448,-1024.)):
        cpu.mem_write(addr,struct.pack('<f',value))
    def resource_call(uc,ip,size,user):
        sp=uc.reg_read(UC_X86_REG_ESP)
        pop=0
        if ip==0x405c30:
            uc.reg_write(UC_X86_REG_EAX,resource)
        elif ip==base+0x3000:
            put(word(sp+8),raster)
            uc.reg_write(UC_X86_REG_EAX,1)
            pop=24
        uc.reg_write(UC_X86_REG_ESP,sp+4+pop)
        uc.reg_write(UC_X86_REG_EIP,word(sp))
    for addr in (0x405c30,base+0x3000,base+0x3100):
        cpu.hook_add(UC_HOOK_CODE,resource_call,begin=addr,end=addr)
    factor=struct.unpack('<f',cpu.mem_read(0xcfdb50,4))[0]
    for group in (0xe11f2425,0xc8156be2):
        put(table,group)
        side=1024 if fixed and group==0xe11f2425 else 256
        for x,y in ((-4096,-4096),(4096,4096),(0,0),(2048,-4032),(2200,-3912),(2300,-3800),(-2100,1000)):
            cpu.mem_write(point,struct.pack('<3f',x,y,0))
            cpu.mem_write(stack,struct.pack('<3I',stop,point,out))
            cpu.reg_write(UC_X86_REG_ECX,terrain)
            cpu.reg_write(UC_X86_REG_ESP,stack)
            cpu.emu_start(0xbe9280,stop,count=1000)
            assert cpu.reg_read(UC_X86_REG_EIP)==stop
            assert cpu.reg_read(UC_X86_REG_ESP)==stack+12
            ix,iy=[int((n/8192+.5)*(side-1)+.5) for n in (x,y)]
            raw=struct.unpack_from('<H',pixels,2*(iy*side+ix))[0]
            expected=raw*factor*2048-1024
            actual=struct.unpack('<f',cpu.mem_read(out,4))[0]
            if abs(expected-actual)>0.001:
                raise ValueError((hex(group),x,y,expected,actual))
    print(exe.name,'full terrain height reader passed for both resource groups')


if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('original',type=Path)
    parser.add_argument('candidate',type=Path)
    parser.add_argument('f0',type=Path)
    args=parser.parse_args()
    data=args.f0.read_bytes()
    assert struct.unpack_from('>II',data,4)==(1024,1024) and len(data)==20+2*1024**2
    check(args.original,data[20:],False)
    check(args.candidate,data[20:],True)
