#![forbid(unsafe_code)]
#![doc = include_str!("../README.md")]
//! Transport-independent codecs based on static client and runtime evidence.
//! Inputs are application payloads. WebSocket messages must be complete and
//! unmasked. No networking, authentication, simulation or disk I/O.

pub mod checksum;
pub mod citybox;
pub mod playlog;
pub mod server_delta;
pub mod websocket;

/// Advertised by the inspected client's handshake writer. A transport adapter
/// must explicitly verify compatibility; modern version-13-only acceptance is
/// not implied by the application codec.
pub const CLIENT_WEBSOCKET_VERSION: u8 = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    LimitExceeded,
    Truncated,
    InvalidLength,
    WrongDirection,
    InvalidChecksum,
}

impl Error {
    pub const fn code(self) -> &'static str {
        match self {
            Self::LimitExceeded => "protocol.limit_exceeded",
            Self::Truncated => "protocol.truncated",
            Self::InvalidLength => "protocol.invalid_length",
            Self::WrongDirection => "protocol.wrong_direction",
            Self::InvalidChecksum => "protocol.invalid_checksum",
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code())
    }
}
impl std::error::Error for Error {}
