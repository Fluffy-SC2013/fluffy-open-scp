#![forbid(unsafe_code)]
#![doc = include_str!("../README.md")]

mod stream;
mod validation;
pub use stream::{SaveStream, read_save_bytes};
pub mod edit;
pub mod inspection;
pub mod metadata;
pub mod resource_output;
#[cfg(feature = "share")]
pub mod share;

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    #[error("save exceeds {0} limit")]
    Limit(&'static str),
    #[error("truncated save at byte {0}")]
    Truncated(usize),
    #[error("unsupported {field} version {value}")]
    Unsupported { field: &'static str, value: u32 },
    #[error("invalid save: {0}")]
    Invalid(&'static str),
    #[error("map {id:08x} checksum mismatch")]
    Checksum { id: u32 },
    #[error("gzip: {0}")]
    Compression(#[source] std::io::Error),
}
impl Error {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Limit(_) => "save.limit",
            Self::Truncated(_) => "save.truncated",
            Self::Unsupported { .. } => "save.unsupported",
            Self::Invalid(_) => "save.invalid",
            Self::Checksum { .. } => "save.checksum",
            Self::Compression(_) => "save.compression",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub max_input_bytes: usize,
    pub max_decoded_bytes: usize,
    pub max_maps: usize,
    pub max_cells_per_map: usize,
    pub max_total_cells: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            max_input_bytes: 128 << 20,
            max_decoded_bytes: 128 << 20,
            max_maps: 1024,
            max_cells_per_map: 4_194_304,
            max_total_cells: 32_000_000,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    Raw,
    Gzip,
}

/// Original input and the exact decompressed snapshot remain available.
/// Successful inspection validates only header/maps, not the opaque remainder.
pub struct Save {
    original: Vec<u8>,
    decoded: Option<Vec<u8>>,
    encoding: Encoding,
    limits: Limits,
}
impl Save {
    pub fn parse(input: &[u8], limits: Limits) -> Result<Self, Error> {
        if input.len() > limits.max_input_bytes {
            return Err(Error::Limit("input bytes"));
        }
        Self::parse_owned(input.to_vec(), limits)
    }

    /// Consume the read buffer. Raw snapshots share their original storage.
    pub fn parse_owned(input: Vec<u8>, limits: Limits) -> Result<Self, Error> {
        if input.len() > limits.max_input_bytes {
            return Err(Error::Limit("input bytes"));
        }
        let encoding = if input.starts_with(&[0x1f, 0x8b]) {
            Encoding::Gzip
        } else {
            Encoding::Raw
        };
        let decoded = if encoding == Encoding::Gzip {
            let mut decoder = flate2::bufread::GzDecoder::new(input.as_slice());
            let bytes = stream::read_blocks(&mut decoder, limits.max_decoded_bytes, 64 * 1024)
                .map_err(Error::Compression)?;
            if bytes.len() > limits.max_decoded_bytes {
                return Err(Error::Limit("decoded bytes"));
            }
            // A save is one gzip member. Never silently ignore concatenated or
            // trailing data; no guessed merge semantics for independent states.
            if !decoder.get_ref().is_empty() {
                return Err(Error::Invalid("trailing gzip data"));
            }
            Some(bytes)
        } else {
            if input.len() > limits.max_decoded_bytes {
                return Err(Error::Limit("decoded bytes"));
            }
            None
        };
        Snapshot::parse(decoded.as_deref().unwrap_or(&input), limits)?;
        Ok(Self {
            original: input,
            decoded,
            encoding,
            limits,
        })
    }
    pub fn original_bytes(&self) -> &[u8] {
        &self.original
    }
    pub fn decoded_bytes(&self) -> &[u8] {
        self.decoded.as_deref().unwrap_or(&self.original)
    }
    pub fn encoding(&self) -> Encoding {
        self.encoding
    }
    pub fn inspect(&self) -> Result<Snapshot<'_>, Error> {
        Snapshot::parse(self.decoded_bytes(), self.limits)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    pub version: u32,
    pub game_id: u32,
    pub scripts_version: u32,
    pub environment: u32,
    pub ticks: u32,
    pub next_uid: u32,
    pub addon_count: u32,
    pub skill_count: u32,
    pub map_version: u32,
}

#[derive(Debug)]
pub struct Map<'a> {
    pub id: u32,
    pub side: usize,
    cells: &'a [u8],
    cells_offset: usize,
    checksum_offset: usize,
}
impl Map<'_> {
    pub fn values(&self) -> impl ExactSizeIterator<Item = i32> + '_ {
        self.cells
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| i32::from_be_bytes(*c))
    }
    pub fn raw_cells(&self) -> &[u8] {
        self.cells
    }
}

#[derive(Debug)]
pub struct Snapshot<'a> {
    pub header: Header,
    pub maps: Vec<Map<'a>>,
    /// Units, paths and later simulation records are retained without claiming
    /// structural validation. This slice begins immediately after the maps.
    pub opaque_tail: &'a [u8],
}
impl<'a> Snapshot<'a> {
    /// Parse already-decompressed bytes without copying cell arrays. Contract
    /// mirrors region_state::map_reader/read_state_prefix for v17/18/20 maps.
    pub fn parse(bytes: &'a [u8], limits: Limits) -> Result<Self, Error> {
        if bytes.len() > limits.max_decoded_bytes {
            return Err(Error::Limit("decoded bytes"));
        }
        let mut r = Reader { bytes, pos: 0 };
        let mut maps = Vec::new();
        let header = read_layout(&mut r, limits, |id, side, start, end| {
            maps.push(Map {
                id,
                side,
                cells: &bytes[start..end],
                cells_offset: start,
                checksum_offset: end,
            });
        })?;
        Ok(Self {
            header,
            maps,
            opaque_tail: &bytes[r.pos..],
        })
    }
}

trait LayoutReader {
    fn block_size(&self) -> usize;
    fn offset(&self) -> usize;
    fn take(&mut self, n: usize) -> Result<&[u8], Error>;
    fn skip(&mut self, mut n: usize) -> Result<(), Error> {
        while n != 0 {
            let block = self.block_size().min(n);
            self.take(block)?;
            n -= block;
        }
        Ok(())
    }
    fn u(&mut self) -> Result<u32, Error> {
        Ok(u32::from_be_bytes(self.take(4)?.try_into().unwrap()))
    }
}

// Keep the owning parser and the host's validation-only path on one format
// contract. Offsets are decoded offsets, never references into scratch space.
fn read_layout(
    r: &mut impl LayoutReader,
    limits: Limits,
    mut visit: impl FnMut(u32, usize, usize, usize),
) -> Result<Header, Error> {
    let version = r.u()?;
    if !matches!(version, 17 | 18 | 20) {
        return Err(Error::Unsupported {
            field: "EcoGame",
            value: version,
        });
    }
    let game_id = r.u()?;
    let scripts_version = r.u()?;
    let addon_count = r.u()?;
    if addon_count > 256 {
        return Err(Error::Limit("addons"));
    }
    r.skip(addon_count as usize * 8)?;
    let environment = r.u()?;
    let skill_count = r.u()?;
    if skill_count > 16384 {
        return Err(Error::Limit("skills"));
    }
    r.skip(skill_count as usize * 8)?;
    let ticks = r.u()?;
    let next_uid = r.u()?;
    if version <= 18 && r.u()? != 0 {
        return Err(Error::Invalid("nonempty legacy skill extension"));
    }
    let count = r.u()? as usize;
    if count > limits.max_maps {
        return Err(Error::Limit("maps"));
    }
    let map_version = r.u()?;
    if !matches!(map_version, 3 | 4) {
        return Err(Error::Unsupported {
            field: "EcoMap",
            value: map_version,
        });
    }
    let mut total = 0usize;
    for _ in 0..count {
        let id = r.u()?;
        let cells = r.u()? as usize;
        if cells > limits.max_cells_per_map {
            return Err(Error::Limit("map cells"));
        }
        total = total
            .checked_add(cells)
            .ok_or(Error::Limit("total cells"))?;
        if total > limits.max_total_cells {
            return Err(Error::Limit("total cells"));
        }
        let side = (cells as f64).sqrt() as usize;
        if side == 0 || side.checked_mul(side) != Some(cells) {
            return Err(Error::Invalid("non-square map"));
        }
        let start = r.offset();
        let mut remaining = cells.checked_mul(4).ok_or(Error::Limit("map bytes"))?;
        let mut sum = 0i64;
        while remaining != 0 {
            let n = remaining.min(r.block_size());
            sum = r
                .take(n)?
                .as_chunks::<4>()
                .0
                .iter()
                .try_fold(sum, |s, v| s.checked_add(i64::from(i32::from_be_bytes(*v))))
                .ok_or(Error::Invalid("map sum overflow"))?;
            remaining -= n;
        }
        let end = r.offset();
        let stored = if map_version == 4 {
            i64::from_be_bytes(r.take(8)?.try_into().unwrap())
        } else {
            r.u()? as i32 as i64
        };
        if sum != stored {
            return Err(Error::Checksum { id });
        }
        visit(id, side, start, end);
    }
    Ok(Header {
        version,
        game_id,
        scripts_version,
        environment,
        ticks,
        next_uid,
        addon_count,
        skill_count,
        map_version,
    })
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}
impl LayoutReader for Reader<'_> {
    fn block_size(&self) -> usize {
        // Keep the original truncation offsets and whole-map slice reads.
        usize::MAX
    }
    fn offset(&self) -> usize {
        self.pos
    }
    fn take(&mut self, n: usize) -> Result<&[u8], Error> {
        let end = self.pos.checked_add(n).ok_or(Error::Limit("offset"))?;
        let value = self
            .bytes
            .get(self.pos..end)
            .ok_or(Error::Truncated(self.pos))?;
        self.pos = end;
        Ok(value)
    }
}
pub use stream::DecodedWindow;
