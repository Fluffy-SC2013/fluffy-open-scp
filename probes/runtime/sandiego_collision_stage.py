"""Select a 512-cell collision face for the 8192 m isolated San Diego test."""
import hashlib
import sys
from pathlib import Path

from half_coast_stage import ENVIRONMENT
from edgewater_native_sizing import stubs, ENVIRONMENT as TEMPLATE

SOURCE = 'b0415c9486b284a69b6e108a2c08c2ce3d24d5542b45fefadaa9d0aed7455872'

def stage(source):
    if hashlib.sha256(source).hexdigest() != SOURCE:
        raise ValueError('Unexpected frontage executable revision')
    prototype = next(row[3] for row in stubs() if row[0] == 'physicsFace')
    target = prototype.replace(TEMPLATE.to_bytes(4,'little'),ENVIRONMENT.to_bytes(4,'little'))
    before = target.replace(bytes.fromhex('c744240800020000'),bytes.fromhex('c744240800040000'))
    if before == target or source.count(before) != 1:
        raise ValueError('Expected exactly one gated collision allocation')
    return source.replace(before,target)

if __name__ == '__main__':
    data = stage(Path(sys.argv[1]).read_bytes())
    with Path(sys.argv[2]).open('xb') as out:
        out.write(data)
    print(hashlib.sha256(data).hexdigest())
