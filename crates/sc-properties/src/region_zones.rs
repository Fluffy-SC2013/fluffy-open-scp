//! Bounded EcoZone repair after an existing grid expansion. Source: Map/Engine
//! Audit v2, erratum 1. Locate the tail through the established state parser,
//! never by searching for an ID in opaque bytes. Preserve all unrelated bytes.
use crate::region_state::read_bootstrap_layout;

const WHOLE: u32 = 0x79D35EC4;

fn word(bytes: &[u8], at: &mut usize) -> Result<u32, String> {
    let end = at.checked_add(4).ok_or("zone offset overflow")?;
    let raw = bytes.get(*at..end).ok_or("truncated zone")?;
    *at = end;
    Ok(u32::from_be_bytes(raw.try_into().unwrap()))
}

fn put(out: &mut Vec<u8>, value: u32) {
    out.extend(value.to_be_bytes());
}

/// Tail rewriter is separate so malformed data and auxiliary spans can be tested
/// without synthetic unit/path records. Only zone-version 3 is accepted.
fn rewrite_tail(bytes: &[u8], old: u32, new: u32) -> Result<Vec<u8>, String> {
    if !old.is_power_of_two() || !new.is_power_of_two() || old < 128 || new <= old || new > 2048 {
        return Err("unsupported zone expansion dimensions".into());
    }
    let pad = (new - old) / 2;
    let mut at = 0;
    let active = word(bytes, &mut at)?;
    let slots = word(bytes, &mut at)?;
    let version = word(bytes, &mut at)?;
    if active == 0 || active > slots || slots > 16384 || version != 3 {
        return Err("unsupported zone header".into());
    }
    let mut out = bytes[..at].to_vec();
    let mut seen = std::collections::BTreeSet::new();
    let mut whole = false;
    for _ in 0..active {
        let slot = word(bytes, &mut at)?;
        let id = word(bytes, &mut at)?;
        let count = word(bytes, &mut at)?;
        if slot >= slots || !seen.insert(slot) || count > old * old {
            return Err("invalid zone slot or span count".into());
        }
        let is_whole = id == WHOLE;
        if is_whole && (whole || count != old) {
            return Err("whole-city zone does not cover source grid".into());
        }
        whole |= is_whole;
        put(&mut out, slot);
        put(&mut out, id);
        put(&mut out, if is_whole { new } else { count });
        for index in 0..count {
            let row = word(bytes, &mut at)?;
            let x0 = word(bytes, &mut at)?;
            let x1 = word(bytes, &mut at)?;
            if row >= old || x0 > x1 || x1 > old {
                return Err("zone span outside source grid".into());
            }
            if is_whole {
                if [row, x0, x1] != [index, 0, old] {
                    return Err("whole-city zone is incomplete".into());
                }
            } else {
                for value in [row + pad, x0 + pad, x1 + pad] {
                    put(&mut out, value);
                }
            }
        }
        if is_whole {
            for row in 0..new {
                for value in [row, 0, new] {
                    put(&mut out, value);
                }
            }
        }
        let start = at;
        let bins = word(bytes, &mut at)? as usize;
        if bins > 0x3fff {
            return Err("zone bin limit".into());
        }
        let end = at.checked_add(bins * 8 + 24).ok_or("zone tail overflow")?;
        out.extend(bytes.get(start..end).ok_or("truncated zone local state")?);
        at = end;
    }
    if !whole {
        return Err("missing whole-city zone".into());
    }
    // Global bins, carriers, history and timer bytes remain opaque and identical.
    out.extend(&bytes[at..]);
    Ok(out)
}

/// Input is an already-expanded, decompressed EGB with old-size zones. The map
/// parser validates v3/v4 sums and returns the structural path-set end offset.
pub fn repair_expanded_state(bytes: &[u8], old_side: u32) -> Result<Vec<u8>, String> {
    let (state, layout) = read_bootstrap_layout(bytes)?;
    let side = state.maps.first().ok_or("missing maps")?.size;
    if state.maps.iter().any(|m| m.size != side) {
        return Err("inconsistent expanded map dimensions".into());
    }
    let tail = rewrite_tail(&bytes[layout.end..], old_side, side as u32)?;
    let mut out = bytes[..layout.end].to_vec();
    out.extend(tail);
    let (readback, readback_layout) = read_bootstrap_layout(&out)?;
    if readback.maps.iter().any(|m| m.size != side)
        || readback_layout.end != layout.end
        || out[..layout.end] != bytes[..layout.end]
    {
        return Err("zone repair changed state prefix".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Vec<u8> {
        let mut b = Vec::new();
        for v in [2, 2, 3, 0, WHOLE, 128] {
            put(&mut b, v);
        }
        for row in 0..128 {
            for v in [row, 0, 128] {
                put(&mut b, v);
            }
        }
        b.extend([0; 28]);
        for v in [1, 0xc51657e5, 1, 10, 20, 30, 1, 0x12345678, 5] {
            put(&mut b, v);
        }
        b.extend([0x55; 24]);
        b.extend(b"GLOBAL-BINS-HISTORY-SENTINEL");
        b
    }
    #[test]
    fn expands_whole_and_shifts_player_spans_preserving_tail() {
        for side in [256, 512] {
            let b = fixture();
            let out = rewrite_tail(&b, 128, side).unwrap();
            assert_eq!(out.len() - b.len(), (side as usize - 128) * 12);
            let mut at = 24;
            for row in 0..side {
                assert_eq!(
                    [
                        word(&out, &mut at).unwrap(),
                        word(&out, &mut at).unwrap(),
                        word(&out, &mut at).unwrap()
                    ],
                    [row, 0, side]
                );
            }
            at += 28 + 12;
            let pad = (side - 128) / 2;
            assert_eq!(
                [
                    word(&out, &mut at).unwrap(),
                    word(&out, &mut at).unwrap(),
                    word(&out, &mut at).unwrap()
                ],
                [10 + pad, 20 + pad, 30 + pad]
            );
            assert!(out.ends_with(&b[b.len() - 62..]));
        }
    }
    #[test]
    fn rejects_truncation_and_incomplete_source_zone() {
        let b = fixture();
        assert!(rewrite_tail(&b[..100], 128, 256).is_err());
        let mut b = b;
        b[32..36].copy_from_slice(&127_u32.to_be_bytes());
        assert!(rewrite_tail(&b, 128, 256).is_err());
        assert!(rewrite_tail(&fixture(), 128, 128).is_err());
    }
}
