"""Local captured-code checks. No process attachment or disk EXE writes."""
import os
import struct
import unittest

from capstone import Cs,CS_ARCH_X86,CS_MODE_32
from unicorn import Uc,UC_ARCH_X86,UC_MODE_32,UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_ECX,UC_X86_REG_ESP

from audit_map_runtime_snapshot import load_snapshot
from map_runtime_resolver import resolve
from map_runtime_zoning import DELTA,GRID_SIZE,relocate


@unittest.skipUnless(os.environ.get('OPENSCP_RUNTIME_SNAPSHOT'),'Local retail snapshot not supplied')
class ZoningMachineTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.metadata,cls.sections,reader=load_snapshot(os.environ['OPENSCP_RUNTIME_SNAPSHOT'])
        cls.read=staticmethod(reader)
        cls.anchors=resolve(cls.sections,reader)

    def test_relocated_init_initializes_961_buckets_and_preserves_bounds(self):
        plan=relocate(self.anchors,self.read,0x20000000)
        self.assertEqual(len(plan['changes']),31)
        uc=Uc(UC_ARCH_X86,UC_MODE_32)
        for address,data in self.sections:
            page=address&~4095
            uc.mem_map(page,((address-page+len(data)+4095)//4096)*4096)
            uc.mem_write(address,data)
        for address in (0x20000000,0x30000000,0x31000000):uc.mem_map(address,0x10000)
        uc.mem_write(0x20000000,plan['body'])
        grid=0x30000000
        uc.mem_write(grid+GRID_SIZE,b'BOUNDARY')
        uc.reg_write(UC_X86_REG_ECX,grid)
        stack=0x31008000
        stop=0x2000f000
        bounds=(-4096.,-4096.,4096.,4096.,256.)
        uc.mem_write(stack,struct.pack('<I5f',stop,*bounds))
        uc.reg_write(UC_X86_REG_ESP,stack)
        # Isolate native slot destruction: empty buckets require no heap work.
        # This check verifies the compiled loop and ABI, not the game allocator.
        native_init=self.anchors['zoning_constructor']['site']-0xb0
        instructions=list(Cs(CS_ARCH_X86,CS_MODE_32).disasm(
            self.read(native_init,117),native_init))
        call=next(i for i in instructions if i.mnemonic=='call')
        clear=int(call.op_str,16)
        uc.mem_write(clear,b'\xc3')
        buckets=[]
        def on_code(machine,address,size,user):
            if address==clear:buckets.append(machine.reg_read(UC_X86_REG_ECX))
        uc.hook_add(UC_HOOK_CODE,on_code)
        uc.emu_start(plan['entries']['init'],stop,count=20000)
        self.assertEqual(buckets,[grid+i*36 for i in range(961)])
        self.assertEqual(struct.unpack('<5f',uc.mem_read(grid+0x708+DELTA,20)),bounds)
        self.assertEqual(bytes(uc.mem_read(grid+0x71c+DELTA,1)),b'\x01')
        self.assertEqual(bytes(uc.mem_read(grid+GRID_SIZE,8)),b'BOUNDARY')
        self.assertEqual(uc.reg_read(UC_X86_REG_ESP),stack+24)

    def test_changed_clamp_is_rejected(self):
        address=self.anchors['zoning_constructor']['site']+0xea4
        def changed(start,length):
            data=bytearray(self.read(start,length))
            if start<=address+2<start+length:data[address+2-start]=5
            return bytes(data)
        with self.assertRaisesRegex(ValueError,'Changed zoning limit'):
            relocate(self.anchors,changed,0x20000000)

    def test_overlapping_code_allocation_rejected(self):
        with self.assertRaisesRegex(ValueError,'overlap'):
            relocate(self.anchors,self.read,self.anchors['zoning_constructor']['site'])


if __name__=='__main__':unittest.main()
