"""Build the PR15 test package from the verified joint-test R1 providers."""
import argparse
import gzip
import hashlib
import io
import math
import struct
from pathlib import Path
from zipfile import ZipFile, ZIP_DEFLATED

from half_coast_settlement_and_dataview_audit import parse_egb_layout
from half_coast_shipping_rail_snap_audit import iter_dbpf_entries, parse_property_bag, parse_egb_transport_summary

CLAIM = '000_OpenSCP_HalfCoast_8192_Claim.package'
R1 = 'c8ae9b2362e2991f509705b91dc9fa0b8a2ed89d6a8c7a32d7bf9a9930b8ab24'
CITY = (0x08068AED, 0x77FA899E, 0x031BDB87)
ROAD, SEA, SHORE, RAIL = 0x017A430A, 0xF2C46AA3, 0x04F90CCD, 0x7B7A0394
INVALID = 0xffffffff


def line(x, ys, z):
    return [(x, y, z) for y in ys]


def encode_paths(routes):
    """Encode EcoPathSet v6 with shared junctions and closed incidence rings."""
    points = {}
    incidence = []
    segments = []
    tangents = []
    paths = []
    for path_index, (entry, vertices) in enumerate(routes):
        start = len(segments)
        for a, b in zip(vertices, vertices[1:]):
            ends = []
            for direction, xyz in enumerate((a, b)):
                if xyz not in points:
                    points[xyz] = len(points)
                    incidence.append([])
                pt = points[xyz]
                incidence[pt].append(2 * len(segments) + direction)
                ends.append(pt)
            delta = tuple(b[i] - a[i] for i in range(3))
            tangent = len(tangents)
            tangents.extend([delta, delta])
            segments.append([*ends, tangent, tangent + 1, 0, 0, path_index])
        paths.append((entry, start, len(segments)-1, len(segments)-start, INVALID, INVALID))
    for ring in incidence:
        for i, half in enumerate(ring):
            segments[half//2][4 + half%2] = ring[(i+1)%len(ring)]
    # GetNextPathSegment requires exactly one neighbour with the same path
    # index at each interior vertex. A junction must terminate the path.
    for _, first, last, count, _, _ in paths:
        current = first
        for _ in range(count - 1):
            point = segments[current][1]
            if len(incidence[point]) != 2:
                raise ValueError(f'Interior path junction at segment {current}')
            following = segments[current][5] // 2
            if following != current + 1 or segments[following][6] != segments[current][6]:
                raise ValueError('Path chain terminates before its declared last segment')
            current = following
        if current != last:
            raise ValueError('Path descriptor end mismatch')
    out = io.BytesIO()
    def write(fmt, *values):
        out.write(struct.pack('>' + fmt, *values))
    write('3I', 6, len(points), 0)
    for xyz in points:
        write('3f', *xyz)
    write('2I', len(tangents), 0)
    for xyz in tangents:
        write('3f', *xyz)
    write('2I', len(segments), 0)
    for row in segments:
        write('7I', *row)
    write('I', len(points))
    for ring in incidence:
        write('I', ring[-1])
    for _ in points:
        write('3I', 0, INVALID, INVALID)
    write('2I', len(paths), 0)
    for row in paths:
        write('6I', *row)
    write('2I', 0, 0)
    return out.getvalue()


def sea_level(descriptor):
    field = parse_property_bag(descriptor).get(0x0E16BE1A)
    if not field or field[:2] != ('Scalar', 13) or not math.isfinite(field[2]):
        raise ValueError('Region descriptor missing valid sea level')
    return field[2]


def retail_resource(path, key):
    for t, g, i, data in iter_dbpf_entries(path.read_bytes(), {key[0]}):
        if (t, g, i) == key:
            return data
    raise ValueError(f'Missing retail reference {key} in {path}')


def navigation_height(target_descriptor, retail_data):
    descriptor = retail_resource(retail_data / 'SimCity_RegionTerrain0.package',
                                 (0x00B1B104, 0xC2A9C48F, 0x51E7A18D))
    donor = retail_resource(retail_data / 'SimCityDataEP1.package',
                            (0x08068AED, 0xDACB5A49, 0x031BDB87))
    paths = parse_egb_transport_summary(gzip.decompress(donor))['paths']
    lanes = [p['zRange'] for p in paths if p['entryId'] == '0xF2C46AA3']
    if len(lanes) != 1 or lanes[0][0] != lanes[0][1]:
        raise ValueError('Expected one level Cape Trinity reference lane')
    offset = lanes[0][0] - sea_level(descriptor)
    # All 1,404 retail offshore path records share this relative height.
    if offset != 7.0:
        raise ValueError('Retail reference diverges from the surveyed offshore waterline')
    return sea_level(target_descriptor) + offset


def fix_city(payload, water_z):
    raw = gzip.decompress(payload)
    state = parse_egb_layout(raw)
    ys = range(-4096, 4097, 256)
    road = (ROAD, line(2048, ys, -846))
    sea = (SEA, line(-220, ys, -870))
    lo, hi = state['unitsTableEnd'], state['pathsEnd']
    if raw[lo:hi] != encode_paths([road, sea]):
        raise ValueError('Unexpected R1 path topology')
    # Each connector ends on an existing vertex, including the boat portal at Y=0.
    shore_y = sorted({-3900, 3900, *range(-3840, 3841, 256)})
    # Split both longitudinal waterways at the shared Y=0 junctions.
    # The terminal's land entrance is west on a northbound snap lane.
    # Half Coast has land to the east, so traverse each shore half southbound.
    routes = [road, (SEA, line(-220, range(-4096, 1, 256), water_z)),
              (SEA, line(-220, range(0, 4097, 256), water_z)),
              (SHORE, line(-64, [y for y in reversed(shore_y) if y <= 0], water_z)),
              (SHORE, line(-64, [y for y in reversed(shore_y) if y >= 0], water_z)),
              (SEA, [(-1024, 0, water_z), (-220, 0, water_z)]),
              (SHORE, [(-220, 0, water_z), (-64, 0, water_z)]),
              (RAIL, line(2112, [-4032, *range(-3840, 4097, 256)], -846))]
    boats = [u for u in state['units'] if u['propId'] == 0xB9426ECA]
    if len(boats) != 1 or boats[0]['position'] != (-1024, 0, -870):
        raise ValueError('Unexpected R1 boat portal position')
    raw = bytearray(raw)
    struct.pack_into('>f', raw, boats[0]['posOffset'] + 8, water_z)
    expected_units = parse_egb_layout(raw)['units']
    result = raw[:lo] + encode_paths(routes) + raw[hi:]
    check = parse_egb_layout(result)
    if check['pathEntries'] != [entry for entry, _ in routes] or check['units'] != expected_units:
        raise ValueError('Transport topology readback failed')
    verify_water_paths(result, water_z)
    return gzip.compress(result, mtime=0)


def verify_water_paths(raw, expected_z):
    summary = parse_egb_transport_summary(raw)
    for entry in (SEA, SHORE):
        paths = [p for p in summary['paths'] if int(p['entryId'], 16) == entry]
        if len(paths) != 3 or any(p['zRange'] != [expected_z, expected_z] for p in paths):
            raise ValueError(f'Half Coast water path {entry:08X} is missing or off level')
    heights = [u['pos'][2] for u in summary['portalUnits'] if u['entryId'] == '0xB9426ECA']
    if heights != [expected_z]:
        raise ValueError('Boat portal does not meet the water path elevation')


def resources(pkg):
    return {(t,g,i): data for t,g,i,data in iter_dbpf_entries(pkg)}


def replace_resource(pkg, key, transform):
    rows = resources(pkg)
    rows[key] = transform(rows[key])
    return write_resources(pkg, rows)


def write_resources(pkg, rows):
    out = bytearray(pkg[:96])
    index = bytearray(struct.pack('<II', 4, 0))
    for (t,g,i), data in sorted(rows.items()):
        n = len(data)
        index.extend(struct.pack('<6IhH', t,g,i,len(out),n | 0x80000000,n,0,1))
        out.extend(data)
    struct.pack_into('<I', out, 36, len(rows))
    struct.pack_into('<I', out, 44, len(index))
    struct.pack_into('<I', out, 64, len(out))
    out.extend(index)
    if resources(out) != rows:
        raise ValueError('DBPF readback mismatch')
    return out


def city_card(data):
    prefix = b'OpenSCPHalfCoast:{Enabled:1,'
    if data.count(prefix) != 1:
        raise ValueError('Missing or ambiguous Half Coast card')
    start = data.index(prefix)
    end = data.index(b'resources:[]}}}', start)
    card = data[start:end]
    flags = b'rail:"false",shipping:"false"'
    if card.count(flags) != 1:
        raise ValueError('Unexpected Half Coast card')
    return data[:start] + card.replace(flags, b'rail:"true",shipping:"true"') + data[end:]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('r1_data', type=Path)
    parser.add_argument('output_zip', type=Path)
    parser.add_argument('--retail-data', type=Path, required=True)
    args = parser.parse_args()
    claim = (args.r1_data / CLAIM).read_bytes()
    if hashlib.sha256(claim).hexdigest() != R1:
        raise ValueError('Expected deployed transport R1 map')
    descriptor = resources(claim)[0x00B1B104, 0x6BEC5DFF, 0x51E7A18D]
    water_z = navigation_height(descriptor, args.retail_data)
    built = {CLAIM: replace_resource(claim, CITY, lambda payload: fix_city(payload, water_z))}
    for name, instance in [('000_LauncherTweak.package', 0x696447EA),
                           ('openscp-panel-runtime-v1.package', 0x7CCC548C)]:
        built[name] = replace_resource((args.r1_data / name).read_bytes(),
                                       (0x67771F5C, 0x40464200, instance), city_card)
    with ZipFile(args.output_zip, 'x', ZIP_DEFLATED) as archive:
        for name, data in built.items():
            archive.writestr('SimCityData/' + name, data)
    with ZipFile(args.output_zip) as archive:
        for name, data in built.items():
            if archive.read('SimCityData/' + name) != data:
                raise ValueError('Archive readback mismatch')


if __name__ == '__main__':
    main()
