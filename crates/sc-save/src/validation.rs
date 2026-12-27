//! Gzip admission for hosts that retain the compressed input only.
use super::{Error, LayoutReader, Limits, Save, read_layout};
use flate2::bufread::GzDecoder;
use std::io::Read;

const BLOCK: usize = 64 * 1024;

struct Check<'a> {
    decoder: GzDecoder<&'a [u8]>,
    block: Vec<u8>,
    pos: usize,
    limit: usize,
}

impl LayoutReader for Check<'_> {
    fn block_size(&self) -> usize {
        self.block.len()
    }
    fn offset(&self) -> usize {
        self.pos
    }

    fn take(&mut self, n: usize) -> Result<&[u8], Error> {
        if n > self.limit - self.pos {
            return Err(Error::Limit("decoded bytes"));
        }
        let out = &mut self.block[..n];
        self.decoder.read_exact(out).map_err(Error::Compression)?;
        self.pos += n;
        Ok(out)
    }
}

impl Save {
    /// Validate one gzip snapshot without retaining decoded bytes or copying
    /// the input. Validate the same layout as Save::parse, then consume the
    /// opaque tail through the gzip trailer. Return the actual decoded size.
    pub fn validate_gzip(input: &[u8], limits: Limits) -> Result<usize, Error> {
        if input.len() > limits.max_input_bytes {
            return Err(Error::Limit("input bytes"));
        }
        let mut block = Vec::new();
        block
            .try_reserve_exact(BLOCK)
            .map_err(|_| Error::Limit("scratch bytes"))?;
        block.resize(BLOCK, 0);
        let mut reader = Check {
            decoder: GzDecoder::new(input),
            block,
            pos: 0,
            limit: limits.max_decoded_bytes,
        };
        read_layout(&mut reader, limits, |_, _, _, _| {})?;
        // Include a sentinel read even for an exactly full snapshot. This
        // checks the trailer CRC and ISIZE and never trusts ISIZE as a bound.
        loop {
            let remaining = reader.limit - reader.pos;
            let len = BLOCK.min(remaining.saturating_add(1));
            let n = reader
                .decoder
                .read(&mut reader.block[..len])
                .map_err(Error::Compression)?;
            if n == 0 {
                break;
            }
            if n > remaining {
                return Err(Error::Limit("decoded bytes"));
            }
            reader.pos += n;
        }
        if !reader.decoder.get_ref().is_empty() {
            return Err(Error::Invalid("trailing gzip data"));
        }
        Ok(reader.pos)
    }
}
