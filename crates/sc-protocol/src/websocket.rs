use crate::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    ClientToServer,
    ServerToClient,
}

/// IDs retain their wire widths. Downstream client code may narrow 64-bit IDs;
/// no claim is made that arbitrary 64-bit identifiers are usable in the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Message<'a> {
    Subscribe {
        box_id: u32,
    },
    Unsubscribe {
        box_id: u32,
    },
    SubscribeReply {
        status: i8,
        box_id: i64,
    },
    UnsubscribeReply {
        status: i8,
        box_id: i64,
    },
    ServerDelta {
        delta_id: i64,
        box_uid: i64,
    },
    BoxUpdate {
        box_id: i64,
    },
    /// Opaque bytes: JSON syntax, encoding and caller-inserted separators are
    /// outside this codec. The encoder adds no NUL or length prefix.
    UiSend(&'a [u8]),
    UiReceive(&'a [u8]),
    /// Preserve unknown extensions without guessing their schema.
    Unknown {
        id: u16,
        payload: &'a [u8],
    },
}

impl Message<'_> {
    pub const fn id(&self) -> u16 {
        match self {
            Self::Subscribe { .. } => 400,
            Self::SubscribeReply { .. } => 401,
            Self::ServerDelta { .. } => 403,
            Self::Unsubscribe { .. } => 406,
            Self::UnsubscribeReply { .. } => 407,
            Self::BoxUpdate { .. } => 609,
            Self::UiSend(_) => 453,
            Self::UiReceive(_) => 452,
            Self::Unknown { id, .. } => *id,
        }
    }
}

fn direction(id: u16) -> Option<Direction> {
    match id {
        400 | 406 | 453 => Some(Direction::ClientToServer),
        401 | 403 | 407 | 609 | 452 => Some(Direction::ServerToClient),
        _ => None,
    }
}

/// Decode one complete application message, borrowing payload bytes. The size
/// limit includes the two-byte ID and is checked before parsing or allocation.
pub fn decode(bytes: &[u8], from: Direction, max_bytes: usize) -> Result<Message<'_>, Error> {
    if bytes.len() > max_bytes {
        return Err(Error::LimitExceeded);
    }
    let header = bytes.get(..2).ok_or(Error::Truncated)?;
    let id = u16::from_be_bytes([header[0], header[1]]);
    if direction(id).is_some_and(|expected| expected != from) {
        return Err(Error::WrongDirection);
    }
    let p = &bytes[2..];
    let expected = match id {
        400 | 406 => Some(4),
        401 | 407 => Some(9),
        403 => Some(16),
        609 => Some(8),
        _ => None,
    };
    if let Some(n) = expected {
        if p.len() < n {
            return Err(Error::Truncated);
        }
        if p.len() != n {
            return Err(Error::InvalidLength);
        }
    }
    // All indexed fields below have exact widths validated above.
    Ok(match id {
        400 => Message::Subscribe {
            box_id: u32::from_be_bytes(p.try_into().unwrap()),
        },
        406 => Message::Unsubscribe {
            box_id: u32::from_be_bytes(p.try_into().unwrap()),
        },
        401 => Message::SubscribeReply {
            status: p[0] as i8,
            box_id: i64::from_be_bytes(p[1..].try_into().unwrap()),
        },
        407 => Message::UnsubscribeReply {
            status: p[0] as i8,
            box_id: i64::from_be_bytes(p[1..].try_into().unwrap()),
        },
        403 => Message::ServerDelta {
            delta_id: i64::from_be_bytes(p[..8].try_into().unwrap()),
            box_uid: i64::from_be_bytes(p[8..].try_into().unwrap()),
        },
        609 => Message::BoxUpdate {
            box_id: i64::from_be_bytes(p.try_into().unwrap()),
        },
        453 => Message::UiSend(p),
        452 => Message::UiReceive(p),
        _ => Message::Unknown { id, payload: p },
    })
}

/// Encode with the same bounds and direction policy as decode. Strict lengths
/// are a library policy; client permissiveness toward trailing bytes is not
/// reproduced. Unknown cannot be used to bypass validation of known IDs.
pub fn encode(message: Message<'_>, from: Direction, max_bytes: usize) -> Result<Vec<u8>, Error> {
    let payload_len = match message {
        Message::Subscribe { .. } | Message::Unsubscribe { .. } => 4,
        Message::SubscribeReply { .. } | Message::UnsubscribeReply { .. } => 9,
        Message::ServerDelta { .. } => 16,
        Message::BoxUpdate { .. } => 8,
        Message::UiSend(p) | Message::UiReceive(p) | Message::Unknown { payload: p, .. } => p.len(),
    };
    let len = payload_len.checked_add(2).ok_or(Error::LimitExceeded)?;
    if len > max_bytes {
        return Err(Error::LimitExceeded);
    }
    if matches!(message, Message::Unknown { id, .. } if direction(id).is_some()) {
        return Err(Error::InvalidLength);
    }
    if direction(message.id()).is_some_and(|expected| expected != from) {
        return Err(Error::WrongDirection);
    }
    let mut bytes = Vec::with_capacity(len);
    bytes.extend_from_slice(&message.id().to_be_bytes());
    match message {
        Message::Subscribe { box_id } | Message::Unsubscribe { box_id } => {
            bytes.extend_from_slice(&box_id.to_be_bytes())
        }
        Message::SubscribeReply { status, box_id }
        | Message::UnsubscribeReply { status, box_id } => {
            bytes.push(status as u8);
            bytes.extend_from_slice(&box_id.to_be_bytes());
        }
        Message::ServerDelta { delta_id, box_uid } => {
            bytes.extend_from_slice(&delta_id.to_be_bytes());
            bytes.extend_from_slice(&box_uid.to_be_bytes());
        }
        Message::BoxUpdate { box_id } => bytes.extend_from_slice(&box_id.to_be_bytes()),
        Message::UiSend(p) | Message::UiReceive(p) | Message::Unknown { payload: p, .. } => {
            bytes.extend_from_slice(p)
        }
    }
    Ok(bytes)
}
