"""Run against the four captured shader libraries used by the D3D verifier."""
import json
from pathlib import Path
import struct
import subprocess
import sys

from verify_native_8k_contours import shader_ranges


def check(root, smoke=None):
    cases = bytearray()
    samples = []
    expected = []
    for quality in range(4):
        originals = []
        for prefix, variant in [("before-", "stock"), ("", "r1")]:
            data = (root / f"lz-shader-{prefix}{quality}.bin").read_bytes()
            ranges = list(shader_ranges(data))
            assert len(ranges) == 4
            for start, end in ranges:
                words = [word for (word,) in struct.iter_unpack("<I", data[start:end])]
                samples.append(words)
                expected.append(variant)
                # GetFunction may return only executable code.
                pos = 1
                while words[pos] & 65535 == 65534:
                    pos += 1 + (words[pos] >> 16)
                stripped = [words[0], *words[pos:]]
                if smoke:
                    if variant == "stock":
                        originals.append(data[start:end])
                    else:
                        original = originals.pop(0)
                        cases.extend(struct.pack("<II", len(original)//4, len(stripped)))
                        cases.extend(original)
                        cases.extend(struct.pack(f"<{len(stripped)}I", *stripped))
                samples.append(stripped)
                expected.append(variant)
                samples.append(words[:-1])
                expected.append(None)
    if smoke:
        subprocess.run([smoke], input=cases, check=True)
    script = Path(__file__).with_name("observe_native_8k_contours.cjs").resolve()
    runner = """
        const classify = require(process.argv[1]);
        const cases = JSON.parse(require('fs').readFileSync(0, 'utf8'));
        console.log(JSON.stringify(cases.map(classify)));
    """
    result = subprocess.check_output(
        ["node", "-e", runner, str(script)], input=json.dumps(samples), text=True
    )
    assert json.loads(result) == expected
    print("32 stock/r1 variants passed with comments, stripped and truncated")


if __name__ == "__main__":
    check(Path(sys.argv[1]), sys.argv[2] if len(sys.argv) > 2 else None)
