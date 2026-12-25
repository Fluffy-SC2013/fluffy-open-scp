"""Replay the retail Half Coast parcel raster instructions in isolated x86 memory.

Supply the pinned r2 executable. The entry state represents the geometry and
chunk selected by AddOrUpdateParcel. The engine allocator is outside this test.
"""
import hashlib
import struct
from pathlib import Path

import pefile
from unicorn import Uc, UC_ARCH_X86, UC_MODE_32
from unicorn.x86_const import UC_X86_REG_EDX, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP

from zoning_grid_queries import parcel_mask_query
from zoning_grid_routing import Layout, MaskIndex
from zoning_polygon_raster import load_tables, polygon_query, rasterize


def main(binary):
    data = binary.read_bytes()
    if hashlib.sha256(data).hexdigest() != 'c1ff066b5fb64bb288f4c0b1a29a17f9ef163a72ce10a725b1aa2c2089d0018b':
        raise ValueError('unexpected Half Coast r2 executable')
    pe = pefile.PE(data=data)
    cpu = Uc(UC_ARCH_X86, UC_MODE_32)
    cpu.mem_map(0x400000, pe.OPTIONAL_HEADER.SizeOfImage)
    cpu.mem_write(0x400000, pe.get_memory_mapped_image())
    scratch = 0x2000000
    cpu.mem_map(scratch, 0x10000)
    frame, grid, record = scratch + 0x4000, scratch + 0x6000, scratch + 0x8000
    cpu.mem_write(grid + 0x718, struct.pack('<f', 256))
    tables = load_tables(Path(__file__).with_name('fixtures') / 'zoning-raster-dev.json')
    count = 0
    for cells in (8, 32):
        layout = Layout((0, 0), (cells, cells))
        for cx in range(cells - 1):
            for cy in range(cells - 1):
                for offsets in (
                    [(230, 40), (230, 100), (300, 100), (300, 40)],
                    [(40, 230), (40, 300), (100, 300), (100, 230)],
                    [(215, 235), (239, 292), (302, 260), (278, 203)],
                ):
                    polygon = [(cx * 256 + x, cy * 256 + y) for x, y in offsets]
                    cpu.mem_write(frame + 0x1c, struct.pack('<I', grid))
                    cpu.mem_write(frame + 0x34, struct.pack('<I', cx))
                    cpu.mem_write(frame + 0x6c, struct.pack('<I', cy))
                    cpu.mem_write(frame + 0xa0, b''.join(struct.pack('<ff', *p) for p in polygon))
                    cpu.mem_write(record + 8, bytes([255]) * 32)
                    cpu.reg_write(UC_X86_REG_ESP, frame)
                    cpu.reg_write(UC_X86_REG_ESI, record)
                    # Entry after memset returns, before parity and edge loops.
                    cpu.reg_write(UC_X86_REG_EDX, cy)
                    cpu.emu_start(0x85c069, 0x85c87b, count=30000)
                    if cpu.reg_read(UC_X86_REG_EIP) != 0x85c87b:
                        raise ValueError('raster failed to return')
                    masks = struct.unpack('<4Q', cpu.mem_read(record + 8, 32))
                    expected = [0] * 4
                    for (x, y), mask in rasterize(layout, polygon, tables):
                        expected[x % 2 + 2 * (y % 2)] = mask
                    if list(masks) != expected:
                        raise ValueError((cx, cy, offsets, masks, expected))
                    index = MaskIndex(layout)
                    index.upsert(73, (cx, cy), masks)
                    middle = tuple(sum(v) / 4 for v in zip(*polygon))
                    if (index.point_query(middle, 10) != [73]
                            or polygon_query(index, polygon, tables, 10) != [73]
                            or parcel_mask_query(index, 73, 10) != [73]):
                        raise ValueError('point, zoning or overlap routing lost parcel')
                    count += 1
    print(f'{count} masks matched retail x86, point / polygon / parcel model checks passed')


if __name__ == '__main__':
    import argparse
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('binary', type=Path)
    main(parser.parse_args().binary)
