//! Play-log outer markers, confirmed on a retail session upload.
//! The inner bytes may be compressed. Action decoding and replay are separate.

use crate::Error;

#[derive(Debug, PartialEq, Eq)]
pub struct Header<'a> {
    pub script_id: u32,
    pub script_version: u32,
    pub sim_ticks: u32,
    /// Big-endian u32 arrays, borrowed in their original order.
    pub addon_ids_be: &'a [u8],
    pub addon_versions_be: &'a [u8],
    /// Actions have version-specific layouts and remain opaque here.
    pub actions: &'a [u8],
}

#[derive(Debug, PartialEq, Eq)]
pub enum HeaderError {
    Truncated,
    UnsupportedVersion(u32),
    AddonLimitExceeded,
}

impl std::fmt::Display for HeaderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Truncated => f.write_str("protocol.playlog.header_truncated"),
            Self::UnsupportedVersion(version) => {
                write!(f, "protocol.playlog.unsupported_version {version}")
            }
            Self::AddonLimitExceeded => f.write_str("protocol.playlog.addon_limit_exceeded"),
        }
    }
}

impl std::error::Error for HeaderError {}

/// Read the v29 header from already-decompressed inner log bytes.
/// Layout is cross-checked against the retail v29 writer. Parsing this header
/// does not validate or apply actions, script compatibility, or dependencies.
pub fn read_v29_header(decoded: &[u8], max_addons: usize) -> Result<Header<'_>, HeaderError> {
    let version_bytes = decoded.get(..4).ok_or(HeaderError::Truncated)?;
    let version = u32::from_be_bytes(version_bytes.try_into().unwrap());
    if version != 29 {
        return Err(HeaderError::UnsupportedVersion(version));
    }
    let fixed = decoded.get(..20).ok_or(HeaderError::Truncated)?;
    let word = |offset| u32::from_be_bytes(fixed[offset..offset + 4].try_into().unwrap());
    let count = usize::try_from(word(16)).map_err(|_| HeaderError::AddonLimitExceeded)?;
    if count > max_addons {
        return Err(HeaderError::AddonLimitExceeded);
    }
    let width = count
        .checked_mul(4)
        .ok_or(HeaderError::AddonLimitExceeded)?;
    let end = width
        .checked_mul(2)
        .and_then(|n| n.checked_add(20))
        .ok_or(HeaderError::AddonLimitExceeded)?;
    let body = decoded.get(..end).ok_or(HeaderError::Truncated)?;
    Ok(Header {
        script_id: word(4),
        script_version: word(8),
        sim_ticks: word(12),
        addon_ids_be: &body[20..20 + width],
        addon_versions_be: &body[20 + width..],
        actions: &decoded[end..],
    })
}

#[derive(Debug, PartialEq, Eq)]
pub struct Envelope<'a> {
    pub encoded_log: &'a [u8],
}

/// Header only. The action-specific payload follows these bytes and must be
/// decoded separately before advancing to another action.
#[derive(Debug, PartialEq, Eq)]
pub struct ActionHeader {
    pub id: u8,
    pub data1: i32,
    pub data2: i32,
    pub bytes_consumed: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ServerDeltaReference {
    pub header: ActionHeader,
    pub stamp: u64,
    pub bytes_consumed: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub struct DeliveryTarget {
    pub header: ActionHeader,
    pub unit_slot: i32,
    pub sink_index: i32,
    pub bytes_consumed: usize,
}

/// Decode an already-located v29 DeliverTransaction (28). Header data1 is
/// the transaction slot. Target validity requires the simulation state.
/// Retail dispatcher VA 0x5EF800 reads two BE i32s before 0x5D3F60.
pub fn read_v29_delivery_target(bytes: &[u8]) -> Result<DeliveryTarget, Error> {
    let header = read_v29_action_header(bytes)?;
    if header.id != 28 {
        return Err(Error::InvalidLength);
    }
    let end = header.bytes_consumed + 8;
    let payload = bytes
        .get(header.bytes_consumed..end)
        .ok_or(Error::Truncated)?;
    Ok(DeliveryTarget {
        unit_slot: i32::from_be_bytes(payload[..4].try_into().unwrap()),
        sink_index: i32::from_be_bytes(payload[4..].try_into().unwrap()),
        header,
        bytes_consumed: end,
    })
}

#[derive(Debug, PartialEq, Eq)]
pub struct KnownAction {
    pub header: ActionHeader,
    pub server_delta_stamp: Option<u64>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct RuleRunState<'a> {
    pub apply_count: i32,
    pub max_apply: i32,
    pub max_possible_map_apply: i32,
    pub selected_ids_be: &'a [u8],
    pub bytes_consumed: usize,
}

/// Retail rule-run state: three i32 values, u32 count, then that many u32 IDs.
/// The IDs are borrowed; validity against a simulation is outside this codec.
pub fn read_v29_rule_run_state(
    bytes: &[u8],
    max_selected: usize,
) -> Result<RuleRunState<'_>, Error> {
    let fixed = bytes.get(..16).ok_or(Error::Truncated)?;
    let word = |offset| u32::from_be_bytes(fixed[offset..offset + 4].try_into().unwrap());
    let count = usize::try_from(word(12)).map_err(|_| Error::LimitExceeded)?;
    if count > max_selected {
        return Err(Error::LimitExceeded);
    }
    let end = count
        .checked_mul(4)
        .and_then(|n| n.checked_add(16))
        .ok_or(Error::LimitExceeded)?;
    let all = bytes.get(..end).ok_or(Error::Truncated)?;
    Ok(RuleRunState {
        apply_count: word(0) as i32,
        max_apply: word(4) as i32,
        max_possible_map_apply: word(8) as i32,
        selected_ids_be: &all[16..],
        bytes_consumed: end,
    })
}

#[derive(Debug, PartialEq, Eq)]
pub enum PrefixStop {
    EndOfInput,
    UnsupportedAction(u8),
    ActionLimit,
}

#[derive(Debug, PartialEq, Eq)]
pub struct KnownPrefix {
    pub actions: Vec<KnownAction>,
    pub bytes_consumed: usize,
    pub stop: PrefixStop,
}

/// Inspect only the statically verified v29 actions 0 (ticks), 23 (event-rule
/// attachment), 25 (server-delta reference), and 34 (sink-rule attachment), plus
/// 1 (rule run state), 2 (current unit selector), 3 (rule attachment index).
/// Action 28 reads a transaction delivery target (unit slot and sink index).
/// This does not simulate them.
/// An unsupported action is left entirely unconsumed. EndOfInput is a byte
/// boundary result, not proof that a complete log or replay was validated.
pub fn read_v29_known_prefix(bytes: &[u8], max_actions: usize) -> Result<KnownPrefix, Error> {
    let mut result = KnownPrefix {
        actions: Vec::new(),
        bytes_consumed: 0,
        stop: PrefixStop::EndOfInput,
    };
    while result.bytes_consumed < bytes.len() {
        if result.actions.len() == max_actions {
            result.stop = PrefixStop::ActionLimit;
            break;
        }
        let rest = &bytes[result.bytes_consumed..];
        let header = read_v29_action_header(rest)?;
        if !matches!(header.id, 0 | 1 | 2 | 3 | 23 | 25 | 28 | 34) {
            result.stop = PrefixStop::UnsupportedAction(header.id);
            break;
        }
        let (stamp, consumed) = if header.id == 1 {
            let payload = &rest[header.bytes_consumed..];
            let state = read_v29_rule_run_state(payload, payload.len() / 4)?;
            (None, header.bytes_consumed + state.bytes_consumed)
        } else if header.id == 3 {
            let end = header.bytes_consumed + 4;
            rest.get(..end).ok_or(Error::Truncated)?;
            (None, end)
        } else if header.id == 28 {
            let target = read_v29_delivery_target(rest)?;
            (None, target.bytes_consumed)
        } else if header.id == 25 {
            let reference = read_v29_server_delta_reference(rest)?;
            (Some(reference.stamp), reference.bytes_consumed)
        } else {
            (None, header.bytes_consumed)
        };
        result.actions.push(KnownAction {
            header,
            server_delta_stamp: stamp,
        });
        result.bytes_consumed += consumed;
    }
    Ok(result)
}

/// Read one already-located v29 ApplyServerDelta action (ID 25).
/// Retail versions >=25 read a big-endian u64 stamp. Callers must not locate
/// actions by scanning arbitrary bytes: preceding action payloads vary in size.
pub fn read_v29_server_delta_reference(bytes: &[u8]) -> Result<ServerDeltaReference, Error> {
    let header = read_v29_action_header(bytes)?;
    if header.id != 25 {
        return Err(Error::InvalidLength);
    }
    let end = header.bytes_consumed + 8;
    let value = bytes
        .get(header.bytes_consumed..end)
        .ok_or(Error::Truncated)?;
    Ok(ServerDeltaReference {
        stamp: u64::from_be_bytes(value.try_into().unwrap()),
        header,
        bytes_consumed: end,
    })
}

/// Retail v29 uses 254/255 for data2 extension/-1. Pre-v27 used 62/63.
/// Source: retail decoder VA 0x5CC1D0, version branch at 0x5CC24B.
pub fn read_v29_action_header(bytes: &[u8]) -> Result<ActionHeader, Error> {
    let raw = bytes.get(..4).ok_or(Error::Truncated)?;
    let word = u32::from_be_bytes(raw.try_into().unwrap());
    let id = ((word >> 24) & 63) as u8;
    if word >> 30 != 3 || id >= 47 {
        return Err(Error::InvalidLength);
    }
    let mut offset = 4;
    let mut extension = || -> Result<i32, Error> {
        let value = bytes.get(offset..offset + 4).ok_or(Error::Truncated)?;
        offset += 4;
        Ok(i32::from_be_bytes(value.try_into().unwrap()))
    };
    let data1 = match word & 0xffff {
        65534 => extension()?,
        65535 => -1,
        value => value as i32,
    };
    let data2 = match (word >> 16) & 255 {
        254 => extension()?,
        255 => -1,
        value => value as i32,
    };
    Ok(ActionHeader {
        id,
        data1,
        data2,
        bytes_consumed: offset,
    })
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
