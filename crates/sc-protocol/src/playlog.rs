//! Play-log outer markers, confirmed on a retail session upload.
//! The inner bytes may be compressed. Action decoding and replay are separate.

use crate::Error;

#[derive(Debug, PartialEq, Eq)]
pub struct Envelope<'a> {
    pub encoded_log: &'a [u8],
}

/// Borrow the bytes between A5/5A markers of one complete upload body.
/// This validates only the envelope and byte limit, not the inner log.
pub fn split_envelope(bytes: &[u8], max_bytes: usize) -> Result<Envelope<'_>, Error> {
    if bytes.len() > max_bytes {
        return Err(Error::LimitExceeded);
    }
    if bytes.len() < 32 {
        return Err(Error::Truncated);
    }
    if bytes[..16] != [0xa5; 16] || bytes[bytes.len() - 16..] != [0x5a; 16] {
        return Err(Error::InvalidLength);
    }
    Ok(Envelope {
        encoded_log: &bytes[16..bytes.len() - 16],
    })
}
