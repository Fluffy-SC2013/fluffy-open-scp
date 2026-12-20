use super::*;
use sc_properties::region_state::StateMap;

// Approximate positive-field terciles of 145 retail city bootstraps.
// Use per-cell means so a larger city does not automatically earn more bars.
pub(crate) const FIELDS: [(&str, u32, u64, u64); 5] = [
    ("wind", 0x5b9db0f3, 106, 220),
    ("water", 0x0f92dc56, 3276800, 4869018),
    ("coal", 0xd779c976, 313064, 595666),
    ("rawOre", 0xd74af22b, 322837, 539529),
    ("crudeOil", 0x76d10ff2, 288183, 462524),
];

pub(crate) fn score(values: &[i32], low: u64, high: u64) -> u8 {
    let total = values.iter().map(|&x| x.max(0) as u64).sum::<u64>() * 100;
    let n = values.len() as u64;
    if total == 0 {
        0
    } else if total <= low * n {
        1
    } else if total <= high * n {
        2
    } else {
        3
    }
}

pub fn ratings(package: &Package) -> Result<[u8; 5], String> {
    let mut result = None;
    for region in sc_properties::region_bootstrap::catalog(package)? {
        for (uid, key) in region.sites {
            if uid == "0" {
                continue;
            }
            if result.is_some() {
                return Err("Expected a single playable city".into());
            }
            let bytes = read(
                package,
                ResourceId {
                    type_id: key.type_id,
                    group: key.group,
                    instance: key.instance,
                },
            )?;
            let state = sc_properties::region_state::read_state(&unpack(&bytes)?)?;
            result = Some(fields(&state.maps)?);
        }
    }
    result.ok_or("Missing city resource grids".into())
}
fn fields(maps: &[StateMap]) -> Result<[u8; 5], String> {
    let mut out = [0; 5];
    for (i, &(key, id, lo, hi)) in FIELDS.iter().enumerate() {
        let mut matches = maps.iter().filter(|m| m.id == id);
        let map = matches
            .next()
            .ok_or_else(|| format!("Missing resource grid {key}"))?;
        if matches.next().is_some() || map.size != 512 || map.values.len() != 512 * 512 {
            return Err(format!("Invalid resource grid {key}"));
        }
        out[i] = score(&map.values, lo, hi);
    }
    Ok(out)
}

pub fn rated_card(card: &str, ratings: [u8; 5]) -> Result<String, String> {
    let mut out = card.to_owned();
    for ((key, ..), value) in FIELDS.iter().zip(ratings) {
        let marker = format!(",{key}:\"");
        let mut offsets = out.match_indices(&marker);
        let index = offsets
            .next()
            .ok_or_else(|| format!("Missing city rating {key}"))?
            .0
            + marker.len();
        if offsets.next().is_some()
            || !matches!(
                out.as_bytes().get(index..index + 2),
                Some([b'0'..=b'3', b'"'])
            )
        {
            return Err(format!("Invalid city rating {key}"));
        }
        out.replace_range(index..index + 1, &value.to_string());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ratings_include_empty_cells_and_check_all_slots() {
        assert_eq!(score(&[0, -1], 100, 200), 0);
        assert_eq!(score(&[2, 0], 100, 200), 1);
        assert_eq!(score(&[2, 2], 100, 200), 2);
        assert_eq!(score(&[3, 3], 100, 200), 3);
        let card = r#"cities:{1026:{x:1,wind:"3",water:"3",coal:"3",rawOre:"3",crudeOil:"3",rail:"true"}}"#;
        assert_eq!(
            rated_card(card, [0, 1, 2, 3, 1]).unwrap(),
            r#"cities:{1026:{x:1,wind:"0",water:"1",coal:"2",rawOre:"3",crudeOil:"1",rail:"true"}}"#
        );
        assert!(rated_card(&card.replace("wind", "coal"), [0; 5]).is_err());
        assert!(fields(&[]).is_err());
    }
}
