//! Surgical map-cell patching. Algorithm follows region_state::edit::patch_maps;
//! validated borrowed map offsets replace the legacy full-unit/path prerequisite.
use crate::{Encoding, Error, Limits, Save, Snapshot};
use std::collections::BTreeMap;
use std::io::Write;

impl Save {
    /// Produce a new in-memory EGB in the input encoding. Original input is
    /// untouched. A no-op preserves original compressed bytes as well.
    pub fn with_map_edits(
        &self,
        environment: u32,
        edits: &BTreeMap<u32, Vec<CellEdit>>,
    ) -> Result<Self, Error> {
        let amended = patch_maps(self.decoded_bytes(), environment, edits, self.limits)?;
        let packed = if amended == self.decoded_bytes() {
            self.original.clone()
        } else if self.encoding == Encoding::Gzip {
            let mut writer =
                flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
            writer.write_all(&amended).map_err(Error::Compression)?;
            writer.finish().map_err(Error::Compression)?
        } else {
            amended.clone()
        };
        let result = Self::parse_owned(packed, self.limits)?;
        if result.decoded_bytes() != amended {
            return Err(Error::Invalid("edited EGB readback differs"));
        }
        Ok(result)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct CellEdit {
    pub x: usize,
    pub y: usize,
    pub value: i32,
}

/// Patch decoded snapshot bytes only, preserving all other bytes including the
/// opaque tail. Later edits to a cell win. Callers compress/export explicitly.
pub fn patch_maps(
    source: &[u8],
    expected_environment: u32,
    edits: &BTreeMap<u32, Vec<CellEdit>>,
    limits: Limits,
) -> Result<Vec<u8>, Error> {
    let state = Snapshot::parse(source, limits)?;
    if state.header.environment != expected_environment {
        return Err(Error::Invalid("unexpected environment"));
    }
    let count = edits
        .values()
        .try_fold(0usize, |n, changes| n.checked_add(changes.len()))
        .ok_or(Error::Limit("edits"))?;
    if count > limits.max_total_cells {
        return Err(Error::Limit("edits"));
    }
    let mut output = source.to_vec();
    for (&id, changes) in edits {
        let mut matches = state.maps.iter().filter(|map| map.id == id);
        let map = matches
            .next()
            .ok_or(Error::Invalid("edit references absent map"))?;
        if matches.next().is_some() {
            return Err(Error::Invalid("ambiguous map"));
        }
        let mut sum = map.values().map(i64::from).sum::<i64>();
        for change in changes {
            if change.x >= map.side || change.y >= map.side {
                return Err(Error::Invalid("cell outside map"));
            }
            let offset = map.cells_offset + (change.y * map.side + change.x) * 4;
            let field = &mut output[offset..offset + 4];
            let previous = i32::from_be_bytes(field.try_into().unwrap());
            sum = sum
                .checked_add(i64::from(change.value) - i64::from(previous))
                .ok_or(Error::Invalid("map sum overflow"))?;
            field.copy_from_slice(&change.value.to_be_bytes());
        }
        if state.header.map_version == 3 {
            let sum = i32::try_from(sum).map_err(|_| Error::Invalid("v3 sum overflow"))?;
            output[map.checksum_offset..map.checksum_offset + 4]
                .copy_from_slice(&sum.to_be_bytes());
        } else {
            output[map.checksum_offset..map.checksum_offset + 8]
                .copy_from_slice(&sum.to_be_bytes());
        }
    }
    Snapshot::parse(&output, limits)?;
    Ok(output)
}
