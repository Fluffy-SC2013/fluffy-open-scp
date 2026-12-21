//! Sequential snapshot reads. Buffers belong to one reader and one revision.
use std::io::{self, BufRead, BufReader, Read};

/// Read up to limit + 1 bytes so the caller can distinguish oversize input
/// from exact EOF and keep its own domain-specific error.
pub fn read_save_bytes(reader: impl Read, limit: usize) -> io::Result<Vec<u8>> {
    read_blocks(reader, limit, 256 * 1024)
}

pub(crate) fn read_blocks(
    mut reader: impl Read,
    limit: usize,
    block: usize,
) -> io::Result<Vec<u8>> {
    let cap = limit.saturating_add(1);
    let mut bytes = Vec::new();
    let mut pos = 0;
    while pos < cap {
        let end = pos.saturating_add(block).min(cap);
        if end > bytes.capacity() {
            let target = end.max(bytes.capacity().saturating_mul(2).min(limit));
            bytes
                .try_reserve_exact(target - pos)
                .map_err(io::Error::other)?;
        }
        bytes.resize(end, 0);
        while pos < end {
            match reader.read(&mut bytes[pos..end]) {
                Ok(0) => {
                    bytes.truncate(pos);
                    return Ok(bytes);
                }
                Ok(n) => pos += n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
    }
    Ok(bytes)
}

// Require an actual end marker and checksum. A plain Take would silently
// turn both excess output and an incomplete trailer into an apparent EOF.
struct Inflate<R> {
    input: BufReader<R>,
    codec: flate2::Decompress,
    limit: u64,
    finished: bool,
}

impl<R: Read> Read for Inflate<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() || self.finished {
            return Ok(0);
        }
        loop {
            let src = self.input.fill_buf()?;
            let eof = src.is_empty();
            let start = self.codec.total_in();
            let pos = self.codec.total_out();
            let count =
                (self.limit.saturating_sub(pos).saturating_add(1)).min(out.len() as u64) as usize;
            let status = self
                .codec
                .decompress(src, &mut out[..count], flate2::FlushDecompress::None)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
            let consumed = (self.codec.total_in() - start) as usize;
            self.input.consume(consumed);
            if self.codec.total_out() > self.limit {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "decoded byte limit",
                ));
            }
            self.finished = status == flate2::Status::StreamEnd;
            let written = (self.codec.total_out() - pos) as usize;
            if written != 0 || self.finished {
                return Ok(written);
            }
            if consumed == 0 {
                return Err(if eof {
                    io::ErrorKind::UnexpectedEof
                } else {
                    io::ErrorKind::InvalidData
                }
                .into());
            }
        }
    }
}

/// Sequential reader for an explicitly selected zlib stream (not an EGB
/// encoding guess). The decoder can never return more than the supplied limit.
pub struct SaveStream<R: Read> {
    decoded: BufReader<Inflate<R>>,
}

impl<R: Read> SaveStream<R> {
    pub fn zlib(input: R, limit: u64) -> Self {
        let input = BufReader::with_capacity(256 * 1024, input);
        let decoder = Inflate {
            input,
            codec: flate2::Decompress::new(true),
            limit,
            finished: false,
        };
        Self {
            decoded: BufReader::with_capacity(64 * 1024, decoder),
        }
    }

    /// Read directly from a decoded window, including after an unaligned read.
    pub fn read_u32(&mut self, little_endian: bool) -> io::Result<u32> {
        let mut word = [0; 4];
        if let Some(src) = self.decoded.buffer().get(..4) {
            word.copy_from_slice(src);
            self.decoded.consume(4);
        } else {
            self.decoded.read_exact(&mut word)?;
        }
        Ok(if little_endian {
            u32::from_le_bytes(word)
        } else {
            u32::from_be_bytes(word)
        })
    }
}

impl<R: Read> Read for SaveStream<R> {
    fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
        self.decoded.read(dst)
    }
}

/// Buffer of already-decoded bytes for native streams that own their CRC,
/// compressed cursor and inflater. Only the owner may refill a drained window.
#[repr(C)]
pub struct DecodedWindow {
    pub data: [u8; 65536],
    pub start: u32,
    pub end: u32,
}
impl DecodedWindow {
    pub fn take(&mut self, limit: usize) -> &[u8] {
        let Some(bytes) = self.data.get(self.start as usize..self.end as usize) else {
            return &[];
        };
        let n = bytes.len().min(limit);
        self.start += n as u32;
        &bytes[..n]
    }
}
