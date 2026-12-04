"""Apply a verified coastal_region forest build to the transport R2.2 test map."""
import argparse
import gzip
import hashlib
import struct
from pathlib import Path

from half_coast_transport_r2 import CITY, resources, write_resources

R22 = "8a747c7f863a73f5e1846a79e7a22e9d6ff8c367b5583b5971de707b3b2c9a5c"
ED = 0x03E421ED
FOREST = 0x1D52BE3E


def forest_record(raw):
    def word(offset):
        return struct.unpack_from(">I", raw, offset)[0]

    env = 16 + 8 * word(12)
    header = env + 20 + 8 * word(env + 4)
    if word(env) != 0xE11F2425 or word(header + 4) != 4:
        raise ValueError("Expected Half Coast v4 EcoMaps")
    pos = header + 8
    matches = []
    for _ in range(word(header)):
        key, cells = struct.unpack_from(">II", raw, pos)
        start = pos + 8
        pos = start + cells * 4 + 8
        if pos > len(raw):
            raise ValueError("Truncated EcoMap")
        if key == FOREST and cells == 512 * 512:
            matches.append(slice(start, pos))
    if len(matches) != 1:
        raise ValueError("Expected one city forest field")
    return matches[0]


def build(base, generated):
    if hashlib.sha256(base).hexdigest() != R22:
        raise ValueError("Expected transport R2.2 baseline")
    rows = resources(base)
    source = resources(generated)
    tiles = {k for k in rows if k[0] == ED}
    if len(tiles) != 341 or tiles != {k for k in source if k[0] == ED}:
        raise ValueError("Forest ED pyramid mismatch")
    for key in tiles:
        old, new = rows[key], source[key]
        if len(old) != 65556 or len(new) != len(old) or old[:20] != new[:20]:
            raise ValueError("Incompatible ED tile")
        updated = bytearray(old)
        updated[21::4] = new[21::4]
        if updated != new:
            raise ValueError("Unexpected non-forest channel change")
        rows[key] = bytes(updated)
    old, new = (gzip.decompress(table[CITY]) for table in (rows, source))
    target = forest_record(old)
    record = new[forest_record(new)]
    cells = struct.unpack_from(">262144i", record)
    total = struct.unpack_from(">q", record, len(record) - 8)[0]
    if any(old[target]) or min(cells) < 0 or max(cells) > 65534 or sum(cells) != total or total <= 0:
        raise ValueError("Invalid forest map or checksum")
    rows[CITY] = gzip.compress(old[:target.start] + record + old[target.stop:], mtime=0)
    return write_resources(base, rows), sum(v > 0 for v in cells)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("baseline", "generated", "output"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    result, count = build(args.baseline.read_bytes(), args.generated.read_bytes())
    with args.output.open("xb") as output:
        output.write(result)
    if args.output.read_bytes() != result:
        raise IOError("Package readback failed")
    print(f"{count} nonzero city forest cells, SHA256 {hashlib.sha256(result).hexdigest()}")
