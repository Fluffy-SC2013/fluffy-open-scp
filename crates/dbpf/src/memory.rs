//! Read an owned in-memory package through the same header/index/RefPack parsers.
use crate::{Error, OverlayEntry, Result, header, index, refpack};
pub fn entries(bytes: &[u8]) -> Result<Vec<OverlayEntry>> {
    let header = header::parse(bytes)?;
    let index = index::parse(bytes, &header)?;
    index
        .iter()
        .map(|entry| {
            let end =
                entry
                    .offset
                    .checked_add(entry.stored_len())
                    .ok_or(Error::OffsetOutOfRange {
                        offset: entry.offset,
                        size: bytes.len() as u64,
                    })?;
            let raw =
                bytes
                    .get(entry.offset as usize..end as usize)
                    .ok_or(Error::OffsetOutOfRange {
                        offset: entry.offset,
                        size: bytes.len() as u64,
                    })?;
            let data = if entry.compressed {
                refpack::decompress(raw, entry.decompressed_size as usize)?
            } else {
                raw.to_vec()
            };
            Ok(OverlayEntry::new(entry.id, data))
        })
        .collect()
}
