"""Verify a captured module and resolve a surface plan without modifying it."""
import argparse
import hashlib
import json
from pathlib import Path

from map_runtime_resolver import resolve
from map_runtime_surface import surface_sites
from map_runtime_zoning import relocate


def load_snapshot(path):
    path = Path(path).resolve()
    metadata = json.loads(path.read_text(encoding='utf-8'))
    rows = []
    base, size = metadata['module']['base'], metadata['module']['size']
    for entry in metadata['sections']:
        file = (path.parent / entry['file']).resolve()
        if not file.is_relative_to(path.parent):
            raise ValueError('Snapshot section escapes capture directory')
        data = file.read_bytes()
        address = entry['address']
        if (len(data) != entry['length'] or
                hashlib.sha256(data).hexdigest() != entry['sha256']):
            raise ValueError('Snapshot section integrity mismatch')
        if not base <= address < address+len(data) <= base+size:
            raise ValueError('Snapshot section outside module')
        if any(address < a+len(b) and a < address+len(data) for a,b,_ in rows):
            raise ValueError('Overlapping snapshot sections')
        rows.append((address,data,entry['executable']))
    def read(address,length):
        for start,data,_ in rows:
            if length > 0 and start <= address and address+length <= start+len(data):
                return data[address-start:address-start+length]
        raise ValueError(f'Outside captured sections: {address:#x}+{length}')
    return metadata, [(a,b) for a,b,executable in rows if executable], read


def audit(path):
    metadata,sections,read = load_snapshot(path)
    anchors = resolve(sections,read)
    sites = surface_sites(anchors,read)
    zoning = relocate(anchors,read,0x20000000)
    return {'mode':'offline-only', 'module':metadata['module'],
            'sections':metadata['sections'], 'anchors':anchors,
            'surfaceSites':[{**s,'original':s['original'].hex(),'scale':s['scale'].hex()} for s in sites],
            'zoningPrototype':{k:v for k,v in zoning.items() if k!='body'},
            'zoningCodeSha256':hashlib.sha256(zoning['body']).hexdigest(),
            'acceptance':'Not deployed; lifecycle, zoning and in-game acceptance pending'}


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('snapshot',type=Path)
    parser.add_argument('output',type=Path)
    args = parser.parse_args()
    if not args.output.resolve().is_relative_to(Path(__file__).resolve().parents[2]/'tmp'):
        parser.error('Write audit output inside project tmp/')
    report = audit(args.snapshot)
    args.output.write_text(json.dumps(report,indent=2),encoding='utf-8')
    print(f"Verified {len(report['surfaceSites'])} surface sites; output: {args.output}")
