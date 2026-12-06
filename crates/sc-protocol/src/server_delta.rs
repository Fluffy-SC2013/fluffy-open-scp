//! Observed retail v4 subset: scalar properties and empty messages/packages.
//! This codec does not generate business events or apply simulation changes.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub max_bytes: usize,
    pub max_items: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Truncated,
    LimitExceeded,
    InvalidMarker,
    InvalidLength,
    UnsupportedVersion(u32),
    UnsupportedProperty { kind: u16, flags: u16 },
    UnsupportedMessages,
    UnsupportedPackages,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code())
    }
}
impl std::error::Error for Error {}

impl Error {
    pub const fn code(self) -> &'static str {
        match self {
            Self::Truncated => "protocol.server_delta.truncated",
            Self::LimitExceeded => "protocol.server_delta.limit_exceeded",
            Self::InvalidMarker => "protocol.server_delta.invalid_marker",
            Self::InvalidLength => "protocol.server_delta.invalid_length",
            Self::UnsupportedVersion(_) => "protocol.server_delta.unsupported_version",
            Self::UnsupportedProperty { .. } => "protocol.server_delta.unsupported_property",
            Self::UnsupportedMessages => "protocol.server_delta.unsupported_messages",
            Self::UnsupportedPackages => "protocol.server_delta.unsupported_packages",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct ObservedV4<'a> {
    pub stamp: u64,
    /// Entries: BE u32 property ID, u16 kind=9, u16 flags=0x8000,
    /// then four raw scalar bytes. No signedness or business meaning inferred.
    pub properties_be: &'a [u8],
    pub addons_be: &'a [u8],
    pub view_only_addons_be: &'a [u8],
    pub bytes_consumed: usize,
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
    limits: Limits,
}

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8], Error> {
        let end = self.pos.checked_add(count).ok_or(Error::LimitExceeded)?;
        if end > self.limits.max_bytes {
            return Err(Error::LimitExceeded);
        }
        let value = self.bytes.get(self.pos..end).ok_or(Error::Truncated)?;
        self.pos = end;
        Ok(value)
    }
    fn u32(&mut self) -> Result<u32, Error> {
        Ok(u32::from_be_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn array(&mut self, width: usize) -> Result<&'a [u8], Error> {
        let count = usize::try_from(self.u32()?).map_err(|_| Error::LimitExceeded)?;
        if count > self.limits.max_items {
            return Err(Error::LimitExceeded);
        }
        self.take(count.checked_mul(width).ok_or(Error::LimitExceeded)?)
    }
}

fn validate_properties(bytes: &[u8]) -> Result<(), Error> {
    if bytes.len() % 12 != 0 {
        return Err(Error::InvalidLength);
    }
    for entry in bytes.chunks_exact(12) {
        let kind = u16::from_be_bytes(entry[4..6].try_into().unwrap());
        let flags = u16::from_be_bytes(entry[6..8].try_into().unwrap());
        if kind != 9 || flags != 0x8000 {
            return Err(Error::UnsupportedProperty { kind, flags });
        }
    }
    Ok(())
}

/// Read one marker-wrapped block, preserving original order and scalar bits.
/// Trailing bytes are left for the caller to parse as subsequent blocks.
/// Limits apply per block and per array. Nonempty messages/packages are refused.
pub fn decode_observed_v4(bytes: &[u8], limits: Limits) -> Result<ObservedV4<'_>, Error> {
    let mut r = Reader {
        bytes,
        pos: 0,
        limits,
    };
    if r.take(16)? != [0x69; 16] {
        return Err(Error::InvalidMarker);
    }
    let version = r.u32()?;
    if version != 4 {
        return Err(Error::UnsupportedVersion(version));
    }
    let stamp = u64::from_be_bytes(r.take(8)?.try_into().unwrap());
    let properties_be = r.array(12)?;
    validate_properties(properties_be)?;
    if r.u32()? != 0 {
        return Err(Error::UnsupportedMessages);
    }
    if r.u32()? != 0 {
        return Err(Error::UnsupportedPackages);
    }
    let addons_be = r.array(4)?;
    let view_only_addons_be = r.array(4)?;
    if r.take(16)? != [0x96; 16] {
        return Err(Error::InvalidMarker);
    }
    Ok(ObservedV4 {
        stamp,
        properties_be,
        addons_be,
        view_only_addons_be,
        bytes_consumed: r.pos,
    })
}

/// Serialize only the observed subset. bytes_consumed is decode metadata and
/// has no effect on encoding. All caller-supplied arrays are checked again.
pub fn encode_observed_v4(block: &ObservedV4<'_>, limits: Limits) -> Result<Vec<u8>, Error> {
    let mut size = 64usize;
    for (bytes, width) in [
        (block.properties_be, 12),
        (block.addons_be, 4),
        (block.view_only_addons_be, 4),
    ] {
        if bytes.len() % width != 0 {
            return Err(Error::InvalidLength);
        }
        if bytes.len() / width > limits.max_items || u32::try_from(bytes.len() / width).is_err() {
            return Err(Error::LimitExceeded);
        }
        size = size.checked_add(bytes.len()).ok_or(Error::LimitExceeded)?;
    }
    if size > limits.max_bytes {
        return Err(Error::LimitExceeded);
    }
    validate_properties(block.properties_be)?;
    let mut out = Vec::with_capacity(size);
    out.extend([0x69; 16]);
    out.extend(4u32.to_be_bytes());
    out.extend(block.stamp.to_be_bytes());
    out.extend(((block.properties_be.len() / 12) as u32).to_be_bytes());
    out.extend(block.properties_be);
    out.extend([0; 8]); // empty messages and packages
    for bytes in [block.addons_be, block.view_only_addons_be] {
        out.extend(((bytes.len() / 4) as u32).to_be_bytes());
        out.extend(bytes);
    }
    out.extend([0x96; 16]);
    Ok(out)
}
