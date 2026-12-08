"""Execute proposed x86 trampolines in Unicorn, never in the live game."""
import struct
import unittest
import os

from unicorn import Uc, UC_ARCH_X86, UC_MODE_32
from unicorn.x86_const import (UC_X86_REG_ESP, UC_X86_REG_EFLAGS,
    UC_X86_REG_EAX, UC_X86_REG_EBX, UC_X86_REG_ECX, UC_X86_REG_EDX,
    UC_X86_REG_ESI, UC_X86_REG_EDI, UC_X86_REG_EBP,
    UC_X86_REG_XMM0, UC_X86_REG_XMM1, UC_X86_REG_XMM7)

from map_runtime_surface import build_stub, surface_sites
from test_map_runtime_resolver import PROJECTION, STAMP


def fixture():
    base, helper, constant = 0x110000, 0x120000, 0x200000
    block = bytearray(b'\x90'*0x19b)
    block[:len(STAMP)] = STAMP
    block[4:8] = struct.pack('<I', constant+4)
    block[0x4c:0x5b] = bytes.fromhex('0f28c1f30f5e442450f30f11542418')
    for at, call in ((0x155, 24), (0x18a, 12)):
        block[at:at+9] = b'\xd9\x05'+struct.pack('<I', constant)+b'\xd9\x1c\x24'
        block[at+call:at+call+5] = b'\xe8'+struct.pack('<i',helper-(base+at+call+5))
    projection = bytearray(PROJECTION)
    for at in (2,32):
        struct.pack_into('<I', projection, at, constant)
    sections = [(base, bytes(block)), (0x130000, bytes(projection))]
    anchors = {'projection': {'site':0x130000,'secondSite':0x13001e,
                'widthAddress':constant,'helper':helper}, 'stamp': {'site':base}}
    def read(a,n):
        for start,data in sections:
            if start <= a and a+n <= start+len(data):
                return data[a-start:a-start+n]
        raise ValueError('Out of fixture range')
    return anchors,read,sections


class SurfaceTests(unittest.TestCase):
    def test_resolves_six_sites(self):
        sites = surface_sites(*fixture()[:2])
        self.assertEqual(len(sites),6)
        self.assertEqual(sites[3]['original'], bytes.fromhex('f30f5e442450'))

    def test_rejects_changed_alignment_call(self):
        anchors, read, _ = fixture()
        anchors['projection']['helper'] += 1
        with self.assertRaises(ValueError):
            surface_sites(anchors,read)

    def test_truncated_capture_rejected(self):
        anchors, read, _ = fixture()
        with self.assertRaises(ValueError):
            surface_sites(anchors,lambda a,n:read(a,n)[:80])

    def test_machine_code_preserves_state_and_scales_only_when_enabled(self):
        self.execute_sites(surface_sites(*fixture()[:2]))

    @unittest.skipUnless(os.environ.get('OPENSCP_RUNTIME_SNAPSHOT'), 'Local retail snapshot not supplied')
    def test_captured_retail_machine_code(self):
        from audit_map_runtime_snapshot import load_snapshot
        from map_runtime_resolver import resolve
        _, sections, read = load_snapshot(os.environ['OPENSCP_RUNTIME_SNAPSHOT'])
        self.execute_sites(surface_sites(resolve(sections, read), read))

    def execute_sites(self, sites):
        registers = (UC_X86_REG_EAX,UC_X86_REG_EBX,UC_X86_REG_ECX,
                     UC_X86_REG_EDX,UC_X86_REG_ESI,UC_X86_REG_EDI,UC_X86_REG_EBP)
        for site in sites:
            for enabled in (0,1,2):
                with self.subTest(site=site['name'],enabled=enabled):
                    uc = Uc(UC_ARCH_X86,UC_MODE_32)
                    uc.mem_map(0x100000,0x1000000)
                    uc.mem_write(0x200000,struct.pack('<ff',2048,1024))
                    if site['name'] != 'stampWidth':
                        is_half = site['name']=='stampHalf'
                        offset = 4 if is_half else 2
                        constant = struct.unpack_from('<I',site['original'],offset)[0]
                        uc.mem_write(constant,struct.pack('<f',1024 if is_half else 2048))
                    uc.mem_write(0x200100,struct.pack('<I',enabled))
                    uc.mem_write(0x300050,struct.pack('<f',4))
                    uc.reg_write(UC_X86_REG_ESP,0x300000)
                    # CF=1: the stamp branch after DIVSS must retain it.
                    uc.reg_write(UC_X86_REG_EFLAGS,0x247)
                    for i,r in enumerate(registers): uc.reg_write(r,0x123400+i)
                    one = struct.unpack('<I',struct.pack('<f',1))[0]
                    uc.reg_write(UC_X86_REG_XMM0,one)
                    uc.reg_write(UC_X86_REG_XMM1,0x1234567812345678)
                    stub = build_stub(site,0x140000,0x200100)
                    uc.mem_write(site['address'],stub['patch'])
                    uc.mem_write(stub['address'],stub['body'])
                    end = site['address']+len(site['original'])
                    uc.emu_start(site['address'],end,count=30)
                    self.assertEqual(uc.reg_read(UC_X86_REG_ESP),0x300000)
                    self.assertEqual(uc.reg_read(UC_X86_REG_EFLAGS),0x247)
                    for i,r in enumerate(registers): self.assertEqual(uc.reg_read(r),0x123400+i)
                    self.assertEqual(uc.reg_read(UC_X86_REG_XMM1),0x1234567812345678)
                    if site['name']=='stampHalf':
                        value=struct.unpack('<f',struct.pack('<I',uc.reg_read(UC_X86_REG_XMM7)&0xffffffff))[0]
                        expected=1024
                    elif site['name']=='stampWidth':
                        value=struct.unpack('<f',struct.pack('<I',uc.reg_read(UC_X86_REG_XMM0)&0xffffffff))[0]
                        expected=0.25
                    else:
                        # FSTP to scratch reads ST0 and verifies the x87 stack is usable.
                        uc.mem_write(0x150000,b'\xd9\x1d'+struct.pack('<I',0x200200))
                        uc.emu_start(0x150000,0x150006)
                        value=struct.unpack('<f',uc.mem_read(0x200200,4))[0]
                        expected=2048
                    self.assertEqual(value,expected*(4 if enabled==1 else 1))
                    self.assertEqual(bytes(uc.mem_read(0x200000,8)),struct.pack('<ff',2048,1024))


if __name__=='__main__':
    unittest.main()
