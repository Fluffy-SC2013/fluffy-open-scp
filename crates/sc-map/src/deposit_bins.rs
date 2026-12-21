//! Cape Trinity v17 stores HasCoal, HasOre and HasOil in the global bin
//! table following the zones. The donor city (031BDB87) has all three at 0.
//! Never search the byte stream for IDs: other tables can contain those words.
use crate::native_8k::ratings::{FIELDS, score};
use sc_properties::region_state::observe_unit_ranges;

const IDS: [u32; 3] = [0x5a06_8f86, 0x4fad_14c9, 0x6aad_3f41];
const BAD: &str = "mapEditor.invalidExpandedOutput";

fn word(raw: &[u8], at: usize) -> Result<u32, String> {
    Ok(u32::from_be_bytes(
        raw.get(at..at + 4).ok_or(BAD)?.try_into().unwrap(),
    ))
}

fn offsets(raw: &[u8], mut at: usize) -> Result<[usize; 3], String> {
    let zones = word(raw, at)?;
    let slots = word(raw, at + 4)?;
    if zones == 0 || zones > slots || slots > 16384 || word(raw, at + 8)? != 3 {
        return Err(BAD.into());
    }
    at += 12;
    for _ in 0..zones {
        let spans = word(raw, at + 8)? as usize;
        if spans > 2048 * 2048 {
            return Err(BAD.into());
        }
        at += 12 + 12 * spans;
        let local = word(raw, at)? as usize;
        if local > 16383 {
            return Err(BAD.into());
        }
        at += 28 + 8 * local;
    }
    let count = word(raw, at)? as usize;
    if count > 16383 {
        return Err(BAD.into());
    }
    at += 4;
    let table = raw.get(at..at + count * 8).ok_or(BAD)?;
    let mut result = [0; 3];
    for (index, pair) in table.chunks_exact(8).enumerate() {
        if let Some(slot) = IDS.iter().position(|&id| pair[..4] == id.to_be_bytes()) {
            if result[slot] != 0 {
                return Err(BAD.into());
            }
            result[slot] = at + index * 8 + 4;
        }
    }
    if result.contains(&0) {
        return Err(BAD.into());
    }
    Ok(result)
}

fn expected(raw: &[u8]) -> Result<[(usize, u32); 3], String> {
    let (state, end) = observe_unit_ranges(raw, |_, _| {})?;
    if state.version != 17 {
        return Err(BAD.into());
    }
    let mut edits = [(0, 0); 3];
    for (i, at) in offsets(raw, end)?.into_iter().enumerate() {
        let (_, id, low, high) = FIELDS[2 + i];
        let mut matches = state.maps.iter().filter(|m| m.id == id);
        let grid = matches.next().ok_or(BAD)?;
        if matches.next().is_some() {
            return Err(BAD.into());
        }
        edits[i] = (at, score(&grid.values, low, high) as u32);
    }
    Ok(edits)
}

pub(crate) fn apply(raw: &mut [u8]) -> Result<(), String> {
    for (at, value) in expected(raw)? {
        raw[at..at + 4].copy_from_slice(&value.to_be_bytes());
    }
    verify(raw)
}

pub(crate) fn verify(raw: &[u8]) -> Result<(), String> {
    for (at, value) in expected(raw)? {
        if word(raw, at)? != value {
            return Err(BAD.into());
        }
    }
    Ok(())
}

#[test]
fn rejects_duplicate_missing_or_truncated_global_bins() {
    let mut words = vec![
        1u32, 1, 3, 0, 0x79d35ec4, 0, 1, IDS[0], 9, 0, 0, 0, 0, 0, 0, 3, IDS[2], 0, IDS[1], 0,
        IDS[0], 0,
    ];
    let bytes = |v: &[u32]| v.iter().flat_map(|w| w.to_be_bytes()).collect::<Vec<u8>>();
    assert_eq!(offsets(&bytes(&words), 0).unwrap(), [84, 76, 68]);
    assert!(offsets(&bytes(&words[..21]), 0).is_err());
    words[20] = IDS[1];
    assert!(offsets(&bytes(&words), 0).is_err());
    words[20] = 1;
    assert!(offsets(&bytes(&words), 0).is_err());
}

#[test]
fn retail_donor_only_changes_the_matching_global_values() {
    use sc_properties::region_state::edit::{CellEdit, patch_maps};
    use std::io::Read;
    let Some(dir) = std::env::var_os("OPENSCP_MAP_SOURCE_DIR") else {
        return;
    };
    let ep =
        dbpf::Package::open(std::path::PathBuf::from(dir).join("SimCityDataEP1.package")).unwrap();
    let id = dbpf::ResourceId {
        type_id: 0x08068aed,
        group: 0xdacb5a49,
        instance: 0x031bdb87,
    };
    let data = ep.read(ep.entry(id).unwrap()).unwrap();
    let mut donor = vec![];
    flate2::read::GzDecoder::new(&data[..])
        .read_to_end(&mut donor)
        .unwrap();
    verify(&donor).unwrap();
    let (_, end) = observe_unit_ranges(&donor, |_, _| {}).unwrap();
    let positions = offsets(&donor, end).unwrap();
    for (i, map) in [0xd779_c976, 0xd74a_f22b, 0x76d1_0ff2]
        .into_iter()
        .enumerate()
    {
        let edits = [(
            map,
            vec![CellEdit {
                x: 64,
                y: 64,
                value: 65534,
            }],
        )]
        .into_iter()
        .collect();
        let mut raw = patch_maps(&donor, 0xc815_6be2, &edits).unwrap();
        assert!(verify(&raw).is_err());
        let mut expected = raw.clone();
        expected[positions[i]..positions[i] + 4].copy_from_slice(&1u32.to_be_bytes());
        apply(&mut raw).unwrap();
        assert!(raw == expected);
        let cleared = [(
            map,
            vec![CellEdit {
                x: 64,
                y: 64,
                value: 0,
            }],
        )]
        .into_iter()
        .collect();
        let mut raw = patch_maps(&raw, 0xc815_6be2, &cleared).unwrap();
        apply(&mut raw).unwrap();
        assert!(raw == donor);
    }
}
