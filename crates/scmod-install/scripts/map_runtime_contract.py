"""Prepare/apply additive city-environment support for the verified 8192 runtime.

Only the pinned GOLDEN image, or an exactly reproducible extension of it, is
eligible. Unknown images and unsupported city dimensions fail before packages
are installed. No third-party Python dependencies and no game launching.
"""
import hashlib
from array import array
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys

BASE_SHA = 'ec73512ead5b540ab0f205b83f0380cf05baf76a9284bef61d2b705e5e61f993'
GOLDEN = 0xE11F2425
ERROR = 'mapEditor.runtimeUnsupported'


def sha(data):
    return hashlib.sha256(data).hexdigest()


def align(n, size):
    return (n + size - 1) // size * size


class Image:
    def __init__(self, data):
        self.data = data
        self.pe = struct.unpack_from('<I', data, 60)[0]
        if data[:2] != b'MZ' or data[self.pe:self.pe+4] != b'PE\0\0':
            raise ValueError(ERROR)
        self.optional = self.pe + 24
        if struct.unpack_from('<H', data, self.optional)[0] != 0x10b:
            raise ValueError(ERROR)
        self.table = self.optional + struct.unpack_from('<H', data, self.pe+20)[0]
        count = struct.unpack_from('<H', data, self.pe+6)[0]
        self.sections = [struct.unpack_from('<8sIIII', data, self.table+i*40) for i in range(count)]

    def offset(self, rva):
        for _, _, start, size, offset in self.sections:
            if start <= rva < start+size:
                return offset+rva-start
        raise ValueError(ERROR)

    def rva(self, offset):
        for _, _, start, size, raw in self.sections:
            if raw <= offset < raw+size:
                return start+offset-raw
        raise ValueError(ERROR)


def gates(base):
    if sha(base) != BASE_SHA:
        raise ValueError(ERROR)
    image = Image(base)
    needle = struct.pack('<I', GOLDEN)
    prefixes = [bytes.fromhex(p) for p in ['81bed4030000','81be207a0200','81b8207a0200',
                 '81b8d4030000','81ba207a0200','817c2438']]
    result = []
    at = 0
    while (at := base.find(needle, at)) >= 0:
        prefix, = [p for p in prefixes if base[at-len(p):at] == p]
        if base[at+4] != 0x75:
            raise ValueError(ERROR)
        start = at-len(prefix)
        result.append((image.rva(start), prefix+needle))
        at += 4
    if len(result) != 16:
        raise ValueError(ERROR)
    return result


def branch(site, target):
    return struct.pack('<Bi', 0xe9, target-site-5)


def checksum(data, at):
    work = bytearray(data)
    work[at:at+4] = bytes(4)
    if len(work) % 2:
        work.append(0)
    words = array('H'); words.frombytes(work)
    if sys.byteorder != 'little':
        words.byteswap()
    total = sum(words)
    while total >> 16:
        total = (total & 65535) + (total >> 16)
    return total + len(data)


def build(base, environments):
    image = Image(base)
    envs = sorted(set(environments)-{GOLDEN})
    if not envs:
        return base
    if len(envs) > 100:
        raise ValueError(ERROR)
    opt = image.optional
    section_alignment, file_alignment = struct.unpack_from('<II', base, opt+32)
    last = image.sections[-1]
    rva = align(last[2]+last[1], section_alignment)
    if rva != struct.unpack_from('<I', base, opt+56)[0]:
        raise ValueError(ERROR)
    header = image.table + len(image.sections)*40
    if header+40 > struct.unpack_from('<I', base, opt+60)[0] or base[header:header+40] != bytes(40):
        raise ValueError(ERROR)
    payload = bytearray()
    redirects = []
    for site, original in gates(base):
        payload.extend(b'\xcc'*(align(len(payload),16)-len(payload)))
        entry = rva+len(payload)
        compares = [original]+[original[:-4]+struct.pack('<I', e) for e in envs]
        # One added environment retains the proven e65cc90e encoding exactly.
        jump_size = 2 if len(compares) == 2 else 6
        end = sum(map(len, compares))+(len(compares)-1)*jump_size
        body = bytearray()
        for i, compare in enumerate(compares):
            body.extend(compare)
            if i+1 < len(compares):
                delta = end-len(body)-jump_size
                body.extend(bytes((0x74,delta)) if jump_size == 2 else b'\x0f\x84'+struct.pack('<i',delta))
        payload.extend(body)
        payload.extend(branch(rva+len(payload), site+len(original)))
        redirects.append((site,entry,original))
    raw = align(len(base),file_alignment)
    size = align(len(payload),file_alignment)
    out = bytearray(base)+bytes(raw-len(base))+payload+bytes(size-len(payload))
    struct.pack_into('<8s6I2HI',out,header,b'.ew4096',len(payload),rva,size,raw,0,0,0,0,0x60000020)
    struct.pack_into('<H',out,image.pe+6,len(image.sections)+1)
    struct.pack_into('<I',out,opt+56,align(rva+len(payload),section_alignment))
    struct.pack_into('<I',out,opt+4,struct.unpack_from('<I',base,opt+4)[0]+size)
    out[opt+128:opt+136] = bytes(8)  # PE32 certificate directory
    for site,entry,original in redirects:
        at = image.offset(site)
        out[at:at+len(original)] = branch(site,entry)+b'\x90'*(len(original)-5)
    struct.pack_into('<I',out,opt+64,checksum(out,opt+64))
    return bytes(out)


def supported(base, current):
    if sha(base) != BASE_SHA:
        raise ValueError(ERROR)
    if current == base:
        return {GOLDEN}
    image = Image(current)
    environments = None
    for site, original in gates(base):
        at = image.offset(site)
        if current[at] != 0xe9:
            raise ValueError(ERROR)
        target = site+5+struct.unpack_from('<i',current,at+1)[0]
        pos = image.offset(target)
        prefix = original[:-4]
        found = []
        for _ in range(102):
            if current[pos:pos+len(prefix)] != prefix:
                raise ValueError(ERROR)
            found.append(struct.unpack_from('<I',current,pos+len(prefix))[0])
            pos += len(original)
            if current[pos] == 0x74:
                pos += 2
            elif current[pos:pos+2] == b'\x0f\x84':
                pos += 6
            else:
                break
        values = set(found)
        if not found or found[0] != GOLDEN or (environments is not None and values != environments):
            raise ValueError(ERROR)
        environments = values
    # This verifies EVERY byte, including all jump displacements, the 16 gates,
    # all old executable code and its PE header/checksum. Metadata cannot assert support.
    if build(base, environments) != current:
        raise ValueError(ERROR)
    return environments


def verified_seed(game, profile):
    if not profile or profile.get('format') != 'openscp.verified-runtime-seed/1' or profile.get('target_sha256') != BASE_SHA:
        raise ValueError(ERROR)
    for source in [game/'SimCity/SimCity.exe', game/'SimCity.exe', game/'SimCityUserData/Patches/UpdatedApp/SimCity.exe']:
        if not source.is_file() or source.is_symlink() or not source.resolve().is_relative_to(game):
            continue
        raw = source.read_bytes()
        if len(raw) != profile['source_size'] or sha(raw) != profile['source_sha256']:
            continue
        out = bytearray(raw[:profile['target_size']])
        out.extend(bytes(profile['target_size']-len(out)))
        for row in profile['writes']:
            patch = bytes.fromhex(row['hex']); at = row['offset']
            if at < 0 or at+len(patch) > len(out):
                raise ValueError(ERROR)
            out[at:at+len(patch)] = patch
        if sha(out) != BASE_SHA:
            raise ValueError(ERROR)
        return bytes(out), str(source)
    raise ValueError(ERROR)


def prepare(directory, cities, staging, seed_profile=None):
    if not cities:
        return None
    if any(c['width'] != 8192 or c['height'] != 8192 for c in cities):
        raise ValueError('mapEditor.runtimeSizeUnsupported')
    game = Path(directory).resolve().parent
    executable = game/'SimCity/SimCity-HalfCoast-8192-Frontage.exe'
    if executable.is_symlink() or not executable.resolve().is_relative_to(game):
        raise ValueError(ERROR)
    current = executable.read_bytes() if executable.is_file() else None
    if current is None and staging is None:
        raise ValueError(ERROR)
    baseline = game/'archive'/('SimCity-HalfCoast-8192-Frontage-'+BASE_SHA[:8]+'.exe')
    seed_source = None
    if current is not None and sha(current) == BASE_SHA:
        base = current
    elif baseline.is_file():
        base = baseline.read_bytes()
    else:
        base, seed_source = verified_seed(game, seed_profile)
    before = supported(base, current if current is not None else base)
    required = {int(c['environment']) for c in cities}
    if any(not 0 <= e <= 0xffffffff for e in required):
        raise ValueError(ERROR)
    expanded = before|required
    result = build(base,expanded)
    if not required <= supported(base,result):
        raise ValueError(ERROR)
    path = Path(staging)/'map-runtime.exe' if staging is not None else None
    base_path = Path(staging)/'map-runtime-baseline.exe' if staging is not None else None
    if path is not None:
        path.write_bytes(result)
        base_path.write_bytes(base)
    return {'executable':str(executable),'sourceSha256':sha(current) if current is not None else None,'sha256':sha(result),
            'candidate':str(path) if path else None,'environments':sorted(expanded),'changed':result != current,
            'baseline':str(baseline),'baselineCandidate':str(base_path) if base_path else None,'baselineSha256':BASE_SHA,'gateCount':16,
            'seedSource':seed_source}


def apply(plan):
    if not plan or not plan['changed']:
        return plan
    # Same closed-game boundary as native package installation; check again at commit.
    listing = subprocess.run(['tasklist','/FO','CSV','/NH'],capture_output=True,check=True).stdout.lower()
    if b'"simcity' in listing:
        raise ValueError('mapEditor.runtimeGameRunning')
    target = Path(plan['executable'])
    candidate = Path(plan['candidate'])
    old = target.read_bytes() if target.is_file() else None
    if (sha(old) if old is not None else None) != plan['sourceSha256'] or sha(candidate.read_bytes()) != plan['sha256']:
        raise ValueError('mapEditor.runtimeChanged')
    root = target.parent.parent
    archive = root/'archive'
    if archive.is_symlink() or not archive.resolve().is_relative_to(root):
        raise ValueError(ERROR)
    archive.mkdir(exist_ok=True)
    baseline = Path(plan['baseline'])
    seed = Path(plan['baselineCandidate']).read_bytes()
    if sha(seed) != BASE_SHA or (baseline.exists() and sha(baseline.read_bytes()) != BASE_SHA):
        raise ValueError(ERROR)
    if not baseline.exists():
        baseline.write_bytes(seed)
    previous = archive/(target.stem+'-'+sha(old)[:8]+target.suffix) if old is not None else None
    if previous is not None:
        if previous.exists() and sha(previous.read_bytes()) != sha(old):
            raise ValueError(ERROR)
        if not previous.exists():
            previous.write_bytes(old)
    ledger = root/'MANIFEST.md'
    with ledger.open('a',encoding='utf-8') as handle:
        handle.write('\nMap runtime archive '+str(previous)+' SHA-256 `'+(sha(old) if old is not None else 'new runtime')+'`; additive environment upgrade pending.\n')
    try:
        # Overwrite the existing file to preserve its Windows integrity label.
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(candidate,target)
        if sha(target.read_bytes()) != plan['sha256']:
            raise ValueError('mapEditor.runtimeChanged')
    except BaseException:
        if previous is None:
            target.unlink(missing_ok=True)
        else:
            shutil.copyfile(previous,target)
        raise
    with ledger.open('a',encoding='utf-8') as handle:
        handle.write('Map runtime deployed '+str(target)+' SHA-256 `'+plan['sha256']+'`; environments '+str(plan['environments'])+'; 16 gates statically verified; runtime acceptance pending.\n')
    return plan


def apply_ui(plans, archive_script):
    if not plans:
        return None
    listing = subprocess.run(['tasklist','/FO','CSV','/NH'],capture_output=True,check=True).stdout.lower()
    if b'"simcity' in listing:
        raise ValueError('mapEditor.runtimeGameRunning')
    for plan in plans:
        if plan['name'] not in ['000_LauncherTweak.package','openscp-panel-runtime-v1.package']:
            raise ValueError('mapEditor.runtimeUiInvalid')
        target = Path(plan['directory'])/plan['name']
        previous = sha(target.read_bytes()) if target.exists() else None
        if previous != plan['previousSha256'] or sha(Path(plan['candidate']).read_bytes()) != plan['sha256']:
            raise ValueError('mapEditor.runtimeChanged')
    namespace = {'__name__':'openscp_archive'}
    exec(archive_script,namespace)
    for plan in plans:
        directory = Path(plan['directory']);root = directory.parent
        namespace['GAME_DATA'] = str(directory)
        namespace['ARCHIVE'] = str(root/'archive')
        namespace['MANIFEST'] = str(root/'MANIFEST.md')
        (root/'archive').mkdir(exist_ok=True)
        if plan['previousSha256'] is not None:
            namespace['cmd_archive'](plan['name'])
        namespace['cmd_deploy'](plan['candidate'])
        if sha((directory/plan['name']).read_bytes()) != plan['sha256']:
            raise ValueError('mapEditor.runtimeChanged')
        namespace['append_manifest'](['Map selection registry '+plan['name']+' SHA-256 `'+plan['sha256']+'`; shared provider merged against target, existing map cards and unrelated resources preserved; runtime acceptance pending.'])
    return plans


if __name__ == '__main__':
    try:
        request = json.load(sys.stdin)
        if request['action'] == 'verify':
            result = prepare(request['directory'],request['cities'],None,request.get('runtimeSeedProfile'))
            if result and result['changed']:
                raise ValueError('mapEditor.runtimeInstallRequired')
        elif request['action'] == 'prepare':
            result = prepare(request['directory'],request['cities'],request['staging'],request.get('runtimeSeedProfile'))
        elif request['action'] == 'apply':
            result = apply(request['plan'])
        elif request['action'] == 'apply-ui':
            result = apply_ui(request['plan'],request['archiveScript'])
        else:
            raise ValueError(ERROR)
        print(json.dumps(result))
    except Exception as exc:
        print(str(exc),file=sys.stderr)
        sys.exit(1)
