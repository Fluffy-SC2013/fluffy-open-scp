//! Read a CityBox response body consisting of a gzip state and an opaque tail.

use flate2::bufread::GzDecoder;
use std::{fmt, io, io::Read};

#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    BodyLimitExceeded,
    StateLimitExceeded,
    InvalidGzip(io::Error),
}

impl Error {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::BodyLimitExceeded => "protocol.citybox.body_limit_exceeded",
            Self::StateLimitExceeded => "protocol.citybox.state_limit_exceeded",
            Self::InvalidGzip(_) => "protocol.citybox.invalid_gzip",
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())?;
        if let Self::InvalidGzip(error) = self {
            write!(f, ": {error}")?;
        }
        Ok(())
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidGzip(error) => Some(error),
            _ => None,
        }
    }
}

#[derive(Debug)]
pub struct StateBody<'a> {
    pub gzip_state: &'a [u8],
    pub decoded_state: Vec<u8>,
    pub tail: &'a [u8],
}

/// Validate and decode the first gzip member, including its checksum and size.
/// Preserve all following bytes without interpreting their format. The caller
/// must separately validate the decoded save and enforce any tail contract.
pub fn decode_state_body(
    bytes: &[u8],
    max_body_bytes: usize,
    max_state_bytes: usize,
) -> Result<StateBody<'_>, Error> {
    if bytes.len() > max_body_bytes {
        return Err(Error::BodyLimitExceeded);
    }
    let mut decoder = GzDecoder::new(bytes);
    let limit = u64::try_from(max_state_bytes)
        .unwrap_or(u64::MAX)
        .saturating_add(1);
    let mut decoded_state = Vec::new();
    decoder
        .by_ref()
        .take(limit)
        .read_to_end(&mut decoded_state)
        .map_err(Error::InvalidGzip)?;
    if decoded_state.len() > max_state_bytes {
        return Err(Error::StateLimitExceeded);
    }
    let tail = decoder.into_inner();
    Ok(StateBody {
        gzip_state: &bytes[..bytes.len() - tail.len()],
        decoded_state,
        tail,
    })
}
