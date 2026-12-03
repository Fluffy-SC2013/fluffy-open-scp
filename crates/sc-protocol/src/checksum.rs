//! The game's Content-MD5 representation, not a digest implementation.
use crate::Error;

/// Exactly 32 lowercase ASCII hexadecimal bytes. This is not Base64.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContentMd5([u8; 32]);

impl ContentMd5 {
    pub fn parse(value: &str) -> Result<Self, Error> {
        if value.len() != 32
            || !value
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(Error::InvalidChecksum);
        }
        let mut bytes = [0; 32];
        bytes.copy_from_slice(value.as_bytes());
        Ok(Self(bytes))
    }

    pub fn from_digest(digest: [u8; 16]) -> Self {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut bytes = [0; 32];
        for (i, b) in digest.into_iter().enumerate() {
            bytes[2 * i] = HEX[(b >> 4) as usize];
            bytes[2 * i + 1] = HEX[(b & 15) as usize];
        }
        Self(bytes)
    }

    pub fn as_str(&self) -> &str {
        // Construction always produces ASCII; avoid unchecked UTF-8 conversion.
        std::str::from_utf8(&self.0).expect("ContentMd5 contains ASCII hex")
    }
}
