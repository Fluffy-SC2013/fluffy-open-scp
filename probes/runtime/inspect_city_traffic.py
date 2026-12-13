"""Read an existing city EGB. Never attach to the game or modify the save."""
import argparse
import gzip
import json
from pathlib import Path

from half_coast_settlement_and_dataview_audit import parse_egb_layout

# Retail Game.js kResourceID constants. Missing bins stay null.
GROUPS = {
    "region": {"roads": 0x6C70C8C2, "claimedConnections": 0x0AE18C93},
    "market": {
        "imports": 0x528819B2, "exports": 0x2B829169,
        "truckTripsToday": 0x750D0716, "truckTripsYesterday": 0xD6536881,
        "trackedOilImported": 0x643BD7FB, "trackedCoalImported": 0x8773B227,
    },
    "freight": {
        "producedToday": 0xA3D3B419, "producedYesterday": 0xE0A0DD6E,
        "consumedToday": 0xCF404E3F, "consumedYesterday": 0xAE2B73D0,
        "exportedToday": 0x713B8D02, "exportedYesterday": 0x4D80F155,
        "importedToday": 0x4AAC6549, "importedYesterday": 0xB770FEBE,
    },
    "workers": {
        "importW1": 0x95B4B68F, "importW2": 0x95B4B68C, "importW3": 0x95B4B68D,
        "exportW1": 0x80573CAB, "exportW2": 0x80573CA8, "exportW3": 0x80573CA9,
    },
    "tradeCars": {"incoming": 0xE2314178, "outgoing": 0xAC6777E6},
}


def inspect_city(raw):
    state = parse_egb_layout(raw)
    bins = state["globalBins"]
    flags = state["globalFlags"]
    units = {u["slot"]: u for u in state["units"]}
    sources = [u for u in units.values() if u["propId"] == 0xA9C0518D]
    pairs = [(u["slot"], peer) for u in sources for peer in u["connections"]
             if peer in units and units[peer]["propId"] == 0x0BAE5713
             and u["slot"] in units[peer]["connections"]]
    boxes = {dict(u["bins"]).get(0x29BFE583) for u in units.values()
             if u["propId"] == 0xEAD38A03}
    portals = []
    for u in units.values():
        if u["propId"] != 0xA70FD2CA:
            continue
        values = dict(u["bins"])
        peers = [dict(units[i]["bins"]).get(0x29BFE583) for i in u["connections"] if i in units]
        portals.append({"slot": u["slot"], "roadNearby": values.get(0xBE8317B6),
                        "targets": peers, "missingBoxes": [i for i in peers if i and i not in boxes]})
    return {
        "tick": state["ticks"], "environment": f"{state['environment']:08X}",
        "scriptVersion": int.from_bytes(raw[8:12], "big"),
        "starterCount": sum(u["propId"] == 0xE5B99030 for u in units.values()),
        "trafficPairs": pairs, "roadPortals": portals,
        "connectionControllers": [u["slot"] for u in units.values() if u["propId"] == 0xCDC29DB0],
        "globalFlags": None if flags is None else f"{flags:016X}",
        "ambientTrafficEnabled": None if flags is None else bool(flags & 2),
        **{group: {key: bins.get(i) for key, i in ids.items()} for group, ids in GROUPS.items()},
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("city", type=Path, help="City state_file_*.egb")
    with gzip.open(parser.parse_args().city, "rb") as stream:
        limit = 128 * 1024 * 1024
        payload = stream.read(limit + 1)
        if len(payload) > limit:
            raise ValueError("City state exceeds decompression limit")
    print(json.dumps(inspect_city(payload), indent=2))
