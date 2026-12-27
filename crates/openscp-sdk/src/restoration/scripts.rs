//! Read-only resource inputs for saved scenes. Never execute an EcoGame script.
use super::{PROP, Package, PropertyFile, ResourceId, Value};
use crate::save::Save;
use std::{fs, io, path::Path};

pub(super) const CITY: u32 = 0x40800200;
pub(super) const ADDON: u32 = 0x40800201;
pub(super) const CITY_SCRIPT: u32 = 0x622b9cd7;
const REVISION: u32 = 0x09eeb11c;

/// Packages are in base-game, then save add-on order. Missing and ambiguous
/// entries are (script instance, revision). Neither selects a different revision.
#[derive(Default)]
pub struct SnapshotScripts {
    pub packages: Vec<Package>,
    pub missing: Vec<(u32, u32)>,
    pub ambiguous: Vec<(u32, u32)>,
}

impl SnapshotScripts {
    /// Match a save only against the EcoGame sibling of the canonical
    /// SimCityData directory. Loose fixtures can still supply explicit packs.
    pub fn for_install(save: &Save, data: &Path, loaded: &[Package]) -> io::Result<Option<Self>> {
        let data = data.canonicalize()?;
        if !data
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("SimCityData"))
        {
            return Ok(None);
        }
        let Some(root) = data.parent() else {
            return Ok(None);
        };
        let dir = root.join("SimCityUserData").join("EcoGame");
        if !dir.canonicalize().is_ok_and(|actual| actual == dir) {
            return Ok(None);
        }
        snapshot_scripts(save, &dir, loaded).map(Some)
    }
}

// sc_save::Snapshot validates this prefix for EcoGame 17, 18 and 20.
// Add-on IDs and revisions are parallel big-endian columns, not interleaved.
fn requests(bytes: &[u8]) -> io::Result<Vec<(ResourceId, u32)>> {
    let invalid = io::ErrorKind::InvalidData;
    let word = |pos: usize| {
        bytes
            .get(pos..pos + 4)
            .map(|b| u32::from_be_bytes(b.try_into().unwrap()))
            .ok_or(invalid)
    };
    let count = word(12)? as usize;
    if count > 256 {
        return Err(invalid.into());
    }
    let id = |group, instance| ResourceId {
        type_id: PROP,
        group,
        instance,
    };
    let mut list = vec![(id(CITY, CITY_SCRIPT), word(8)?)];
    let mut seen = std::collections::HashSet::new();
    for i in 0..count {
        let addon = word(16 + i * 4)?;
        if !seen.insert(addon) {
            return Err(invalid.into());
        }
        list.push((id(ADDON, addon), word(16 + (count + i) * 4)?));
    }
    Ok(list)
}

fn identity(package: &Package) -> Option<(ResourceId, u32)> {
    let mut records = package
        .entries()
        .iter()
        .filter(|e| e.id.type_id == PROP && matches!(e.id.group, CITY | ADDON));
    let entry = records.next()?;
    if records.next().is_some() || entry.decompressed_size > 4 << 20 {
        return None;
    }
    let file = PropertyFile::parse(&package.read(entry).ok()?).ok()?;
    match file.get(REVISION)?.scalar()? {
        Value::UInt32(n) if *n != 0 => Some((entry.id, *n)),
        _ => None,
    }
}

fn choose(
    wanted: Vec<(ResourceId, u32)>,
    candidates: impl IntoIterator<Item = ((ResourceId, u32), Package)>,
) -> SnapshotScripts {
    let mut by_key = std::collections::HashMap::new();
    for (key, package) in candidates {
        by_key
            .entry(key)
            .and_modify(|p| *p = None)
            .or_insert(Some(package));
    }
    let mut result = SnapshotScripts::default();
    for key @ (id, revision) in wanted {
        match by_key.remove(&key) {
            Some(Some(p)) => result.packages.push(p),
            Some(None) => result.ambiguous.push((id.instance, revision)),
            None => result.missing.push((id.instance, revision)),
        }
    }
    result
}

/// Match an explicit EcoGame directory to a validated save. Existing data or
/// host-supplied packages pin their own families, even on a version mismatch.
/// Only inspect regular script files directly in this directory.
pub fn snapshot_scripts(
    save: &Save,
    directory: &Path,
    loaded: &[Package],
) -> io::Result<SnapshotScripts> {
    scan(requests(save.decoded_bytes())?, directory, loaded)
}

fn scan(
    mut wanted: Vec<(ResourceId, u32)>,
    directory: &Path,
    loaded: &[Package],
) -> io::Result<SnapshotScripts> {
    wanted.retain(|(id, _)| !loaded.iter().any(|p| p.entry(*id).is_some()));
    let mut candidates = Vec::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if !name.ends_with(".package")
            || !name.contains("-scripts_")
            || !entry.file_type()?.is_file()
        {
            continue;
        }
        let Ok(package) = Package::open(entry.path()) else {
            continue;
        };
        if let Some((id, rev)) = identity(&package)
            && wanted.contains(&(id, rev))
        {
            candidates.push(((id, rev), package));
        }
    }
    Ok(choose(wanted, candidates))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parallel_addon_revisions_do_not_select_by_directory_order() {
        let bytes = [20u32, 444, 72, 2, 123, 789, 34, 56]
            .map(u32::to_be_bytes)
            .concat();
        let ids = requests(&bytes).unwrap();
        assert_eq!(
            ids.iter()
                .map(|(id, v)| (id.group, id.instance, *v))
                .collect::<Vec<_>>(),
            [(CITY, CITY_SCRIPT, 72), (ADDON, 123, 34), (ADDON, 789, 56)]
        );
        assert!(requests(&bytes[..31]).is_err());
        let mut invalid = bytes.clone();
        invalid[20..24].copy_from_slice(&123u32.to_be_bytes());
        assert!(requests(&invalid).is_err());
        invalid[12..16].copy_from_slice(&257u32.to_be_bytes());
        assert!(requests(&invalid).is_err());
    }

    #[test]
    fn exact_metadata_only_and_no_mixed_or_duplicate_families() {
        use crate::package::{OverlayEntry, write_uncompressed_overlay};
        use crate::properties::{Kind, PropType, Property};
        let root = std::env::var_os("TMP")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tmp"));
        let dir = root.join(format!(
            "vk-scripts-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let make = |name: &str, id, n| {
            let props = PropertyFile {
                claimed_count: 1,
                values: vec![Property {
                    hash: REVISION,
                    prop_type: PropType::UInt32,
                    encoding: Default::default(),
                    kind: Kind::Scalar(Value::UInt32(n)),
                }],
            };
            let bytes = write_uncompressed_overlay(&[OverlayEntry::new(
                id,
                props.encode_canonical().unwrap(),
            )])
            .unwrap();
            fs::write(dir.join(name), bytes).unwrap();
        };
        let base = ResourceId {
            type_id: PROP,
            group: CITY,
            instance: CITY_SCRIPT,
        };
        let addon = ResourceId {
            group: ADDON,
            instance: 8,
            ..base
        };
        let wanted = vec![(base, 7), (addon, 9)];
        make("City-Scripts_7.package", base, 6);
        make("City-Scripts_6.package", base, 7);
        make("Addon-Scripts_9.package", addon, 10);
        make("archive.package", addon, 9);
        let result = scan(wanted.clone(), &dir, &[]).unwrap();
        assert_eq!(result.packages.len(), 1);
        assert_eq!(identity(&result.packages[0]), Some((base, 7)));
        assert_eq!(result.missing, [(8, 9)]);
        make("Other-Scripts_7.package", base, 7);
        make("Addon-Scripts_10.package", addon, 9);
        let both = scan(wanted.clone(), &dir, &[]).unwrap();
        assert_eq!(both.ambiguous, [(CITY_SCRIPT, 7)]);
        assert_eq!(both.packages.len(), 1);
        assert_eq!(identity(&both.packages[0]), Some((addon, 9)));
        let pinned = scan(wanted, &dir, &result.packages).unwrap();
        assert!(pinned.ambiguous.is_empty());
        assert_eq!(pinned.packages.len(), 1);
        drop((result, both, pinned));
        fs::remove_dir_all(dir).unwrap();
    }
}
