use std::fmt;

use crate::error::{Error, Result};
use crate::header::{Header, PackageKind};
use crate::reader::Reader;

/// TGI key identifying a resource inside a package.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ResourceId {
    pub type_id: u32,
    pub group: u32,
    pub instance: u32,
}

impl fmt::Display for ResourceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:08X}:{:08X}:{:08X}",
            self.type_id, self.group, self.instance
        )
    }
}

/// One index record: where a resource lives and how to decode it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexEntry {
    pub id: ResourceId,
    /// Per-entry unknown u32 (only read when the index header carries it).
    pub unknown: u32,
    /// Absolute byte offset of the resource payload in the package.
    pub offset: u64,
    /// Stored size; the 0x8000_0000 flag bit is masked off like the C# reader.
    pub compressed_size: u32,
    pub decompressed_size: u32,
    pub flags: u16,
    /// From the i16 compression field: -1 = RefPack-compressed, 0 = stored.
    pub compressed: bool,
}

impl IndexEntry {
    /// Number of payload bytes stored in the file for this entry.
    pub fn stored_len(&self) -> u64 {
        if self.compressed {
            u64::from(self.compressed_size)
        } else {
            u64::from(self.decompressed_size)
        }
    }
}

/// Parse the index (header values + `index_count` entries).
///
/// Mirrors `DatabasePackedFile.Read` in the C# implementation: entry TGI
/// fields are read per-entry unless the index header shares them via bit flags.
pub(crate) fn parse(data: &[u8], header: &Header) -> Result<Vec<IndexEntry>> {
    if header.index_count == 0 {
        return Ok(Vec::new());
    }

    // DBBF carries a 64-bit index offset; on 32-bit targets a plain `as usize`
    // would silently truncate it and parse the index from the wrong place.
    let index_offset = usize::try_from(header.index_offset)
        .ok()
        .filter(|&offset| offset <= data.len())
        .ok_or(Error::OffsetOutOfRange {
            offset: header.index_offset,
            size: data.len() as u64,
        })?;
    let mut r = Reader::new(data, index_offset);
    let values = r.i32()?;
    if !(4..=7).contains(&values) {
        return Err(Error::BadIndexHeaderValues(values));
    }

    let shared_type = if values & (1 << 0) != 0 {
        Some(r.u32()?)
    } else {
        None
    };
    let shared_group = if values & (1 << 1) != 0 {
        Some(r.u32()?)
    } else {
        None
    };
    let shared_unknown = if values & (1 << 2) != 0 {
        Some(r.u32()?)
    } else {
        None
    };

    // Every entry occupies at least MIN_ENTRY_LEN bytes, so a count larger than
    // the remaining bytes allow is bounded here instead of pre-allocating an
    // attacker-chosen `index_count` (up to u32::MAX) entries.
    const MIN_ENTRY_LEN: usize = 4 + 4 + 4 + 2 + 2 + 4; // instance, size, size, flags, offset
    let max_entries = data.len().saturating_sub(index_offset) / MIN_ENTRY_LEN;
    let capacity = usize::try_from(header.index_count)
        .unwrap_or(usize::MAX)
        .min(max_entries);
    let mut entries = Vec::with_capacity(capacity);
    for _ in 0..header.index_count {
        let type_id = match shared_type {
            Some(v) => v,
            None => r.u32()?,
        };
        let group = match shared_group {
            Some(v) => v,
            None => r.u32()?,
        };
        let unknown = match shared_unknown {
            Some(v) => v,
            None => r.u32()?,
        };
        let instance = r.u32()?;

        let offset = match header.kind {
            PackageKind::Dbbf => r.i64()? as u64,
            PackageKind::Dbpf => r.i32()? as u64,
        };

        // The 0x8000_0000 bit is stripped, matching the C# reader; the
        // compression state comes from the i16 flag below, not this bit.
        let compressed_size = r.u32()? & !0x8000_0000;
        let decompressed_size = r.u32()?;
        let compressed_flags = r.i16()?;
        let flags = r.u16()?;

        let compressed = match compressed_flags {
            0 => false,
            -1 => true,
            other => return Err(Error::BadCompressionFlags(other)),
        };

        entries.push(IndexEntry {
            id: ResourceId {
                type_id,
                group,
                instance,
            },
            unknown,
            offset,
            compressed_size,
            decompressed_size,
            flags,
            compressed,
        });
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dbbf_header(index_count: u32, index_offset: u64) -> Header {
        Header {
            kind: PackageKind::Dbbf,
            major_version: 3,
            minor_version: 0,
            index_count,
            index_offset,
            index_size: 0,
        }
    }

    #[test]
    fn dbbf_index_offset_beyond_u32_is_rejected() {
        // 32 位上 `as usize` 会把 0x1_0000_0000 截断为 0 并从文件头误读索引
        let data = 4i32.to_le_bytes().repeat(8);
        let offset = u64::from(u32::MAX) + 1;
        match parse(&data, &dbbf_header(1, offset)) {
            Err(Error::OffsetOutOfRange { offset: o, size }) => {
                assert_eq!((o, size), (offset, data.len() as u64));
            }
            other => panic!("expected OffsetOutOfRange, got {other:?}"),
        }
    }

    #[test]
    fn index_offset_past_end_is_rejected() {
        let data = [0u8; 16];
        for offset in [17u64, u64::MAX] {
            assert!(
                matches!(
                    parse(&data, &dbbf_header(1, offset)),
                    Err(Error::OffsetOutOfRange { .. })
                ),
                "offset {offset:#x}"
            );
        }
        // offset == len：合法边界，随后读 values 报 Truncated
        assert!(matches!(
            parse(&data, &dbbf_header(1, 16)),
            Err(Error::Truncated { .. })
        ));
    }

    #[test]
    fn huge_index_count_is_truncated_not_preallocated() {
        // values = 7（type/group/unknown 共享），之后只有 4 字节：
        // index_count = u32::MAX 时容量按剩余字节封顶，读第一条即 Truncated
        let mut data = Vec::new();
        for v in [7u32, 1, 2, 3, 0] {
            data.extend_from_slice(&v.to_le_bytes());
        }
        assert!(matches!(
            parse(&data, &dbbf_header(u32::MAX, 0)),
            Err(Error::Truncated { .. })
        ));
    }
}
