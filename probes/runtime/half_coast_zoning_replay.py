"""Exercise the candidate game call sites with an emulated city and bounded arrays."""
import argparse
from pathlib import Path
import struct

import pefile
from unicorn import Uc, UC_ARCH_X86, UC_MODE_32, UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_ESP, UC_X86_REG_EIP


def replay(path):
    pe = pefile.PE(str(path))
    cpu = Uc(UC_ARCH_X86, UC_MODE_32)
    cpu.mem_map(0, 0x1000)
    cpu.mem_map(0x400000, pe.OPTIONAL_HEADER.SizeOfImage)
    cpu.mem_write(0x400000, pe.get_memory_mapped_image())
    city = 0x2000000
    cpu.mem_map(city, 0x300000)
    def write(address, *values):
        cpu.mem_write(address, struct.pack('<' + 'I' * len(values), *values))
    def read(address):
        return struct.unpack('<I', cpu.mem_read(address, 4))[0]
    def call(site, this, *args):
        target = site + 5 + struct.unpack('<i', cpu.mem_read(site+1, 4))[0]
        sp, stop = city + 0x2f0000, city + 0x2ff000
        write(sp, stop, *args)
        cpu.reg_write(UC_X86_REG_ECX, this)
        cpu.reg_write(UC_X86_REG_ESP, sp)
        try:
            cpu.emu_start(target, stop, count=500000)
        except Exception as exc:
            raise RuntimeError(f'call {site:x} stopped at {cpu.reg_read(UC_X86_REG_EIP):x}') from exc
        assert cpu.reg_read(UC_X86_REG_EIP) == stop
        assert cpu.reg_read(UC_X86_REG_ESP) == sp + 4*(1+len(args))
        return cpu.reg_read(UC_X86_REG_EAX)
    def floatbits(x):
        return struct.unpack('<I', struct.pack('<f', x))[0]
    # Supply PolyQuery's four-element temporary vector in place of the game heap.
    def reserve(uc, addr, length, user):
        vec, sp = uc.reg_read(UC_X86_REG_ECX), uc.reg_read(UC_X86_REG_ESP)
        count = read(sp+8)
        assert count == 4
        temp = city + 0x30000
        write(vec, temp, temp+count*8, temp+count*8)
        uc.reg_write(UC_X86_REG_ESP, sp+16)
        uc.reg_write(UC_X86_REG_EIP, read(sp))
    cpu.hook_add(UC_HOOK_CODE, reserve, begin=0x537f50, end=0x537f50)
    root = city + 0xf8
    owner = 0x400000 + pe.sections[-1].VirtualAddress
    extended = owner + 16
    wrapper, terrain = city+0x10000, city+0x20000
    write(0xfe0444, wrapper)
    write(wrapper+0x18, terrain)
    write(0xfe0450, city)
    refs, vertices = city+0xa0000, city+0xb0000
    write(city+0x98, refs, refs+16)
    write(city+0xa8, vertices)
    write(refs, 1,1,1,1)
    lot, poly, output = city+0xc0000, city+0xd0000, city+0xe0000
    for half, env, anchors in ((1024, 123, 7), (4096, 0xe11f2425, 31), (1024, 123, 7)):
        write(terrain+0x27a20, env)
        args = list(map(floatbits, (-half,-half,half,half,256)))
        call(0x6f126d, root, *args)
        assert read(owner) == (root if anchors==31 else 0)
        storage = extended if anchors == 31 else root
        for n in range(anchors**2+1):
            arena = city+0xf0000+n*512
            write(storage+n*36, arena+8,arena+8,arena+24)
            write(storage+n*36+20, arena+40,arena+40,arena+440)
        for ax, ay in ((0,0), (anchors-1,anchors-2), (anchors//2, anchors-1)):
            def geometry(x,y,w,h):
                for k,(dx,dy) in enumerate(((0,0),(0,h),(w,h),(w,0))):
                    words = [floatbits(x+dx),floatbits(y+dy)]
                    write(vertices+12*k,*words,0)
                    write(poly+8*k,*words)
            x,y = ax*256-half+225, ay*256-half+220
            geometry(x,y,85,60)
            write(lot,0,1,2,3,73)
            write(lot+0x44,0xffffffff,0xffffffff)
            call(0x85cd65,root,lot)
            assert (read(lot+0x44), read(lot+0x48)) == (ax+anchors*ay,0)
            write(poly+0x40,floatbits(x+45),floatbits(y+40))
            for site,args in ((0x6d97f6,(poly+0x40,1,output)), (0x6dc958,(poly,4,1,output)), (0x6dcbf4,(lot,1,output))):
                write(output,0)
                assert call(site,root,*args)==1 and read(output)==73,(hex(site),ax,ay,hex(read(output)))
            # Update in place, then move to a different anchor and release it.
            call(0x85cd65,root,lot)
            assert read(lot+0x44)==ax+anchors*ay and read(lot+0x48)==0
            other_x = x + (256 if ax == 0 else -256)
            geometry(other_x,y,85,60)
            call(0x85cd65,root,lot)
            assert read(lot+0x44)==(ax+(1 if ax==0 else -1))+anchors*ay
            assert call(0x6d97f6,root,poly+0x40,1,output)==0
            call(0x85d6d7,root,lot)
            assert read(lot+0x48)==0xffffffff
            assert call(0x6d97f6,root,poly+0x40,1,output)==0
            if anchors==31:
                geometry(x-200,y,300,60)
                call(0x6dcbf4,root,lot,4,output)
                assert read(lot+0x44)==read(lot+0x48)==0xffffffff
        call(0x6e1c48,root)
        assert read(owner)==0 and not cpu.mem_read(root+0x71c,1)[0]
    print('Native init/add/point/poly/parcel/remove/shutdown passed for stock, Half Coast, stock')


if __name__ == '__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('exe',type=Path)
    replay(parser.parse_args().exe)
