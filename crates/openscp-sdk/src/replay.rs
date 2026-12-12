//! Ordered offline playback of complete unmasked application messages.
//! No sleeps, sockets, or copies. Stops at the first failure.
use crate::protocol::{
    Error,
    websocket::{self, Direction, Message},
};
use std::time::Duration;

#[derive(Debug, Clone, Copy)]
pub struct Record<'a> {
    pub at: Duration,
    pub from: Direction,
    pub bytes: &'a [u8],
}

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub messages: usize,
    pub total_bytes: usize,
    pub message_bytes: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Failure {
    #[error("record {index}: {error:?}")]
    Codec { index: usize, error: Error },
    #[error("record {index}: timestamp went backwards")]
    TimeOrder { index: usize },
}

impl Failure {
    pub fn code(self) -> &'static str {
        match self {
            Self::Codec { error, .. } => error.code(),
            Self::TimeOrder { .. } => "protocol.replay.time_order",
        }
    }
}

/// Visits records in input order. Indices start at zero. Equal times are allowed.
/// Successful callbacks before a later error are not rolled back.
pub fn play<'a>(
    records: impl IntoIterator<Item = Record<'a>>,
    limits: Limits,
    mut visit: impl FnMut(usize, Record<'a>, Message<'a>),
) -> Result<usize, Failure> {
    let mut remaining = limits.total_bytes;
    let mut previous = Duration::ZERO;
    let mut count = 0;
    for (index, record) in records.into_iter().enumerate() {
        let limit = Failure::Codec {
            index,
            error: Error::LimitExceeded,
        };
        if index >= limits.messages {
            return Err(limit);
        }
        remaining = remaining.checked_sub(record.bytes.len()).ok_or(limit)?;
        if record.at < previous {
            return Err(Failure::TimeOrder { index });
        }
        let message = websocket::decode(record.bytes, record.from, limits.message_bytes)
            .map_err(|error| Failure::Codec { index, error })?;
        visit(index, record, message);
        previous = record.at;
        count += 1;
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Direction::*;
    const LIMITS: Limits = Limits {
        messages: 2,
        total_bytes: 12,
        message_bytes: 6,
    };
    const SUB: Record<'static> = Record {
        at: Duration::from_secs(1),
        from: ClientToServer,
        bytes: &[1, 144, 0, 0, 0, 9],
    };
    #[test]
    fn boundaries_and_order() {
        let run = |record, limits| play([SUB, record], limits, |_, _, _| {});
        assert_eq!(run(SUB, LIMITS), Ok(2));
        for limits in [
            Limits {
                messages: 1,
                ..LIMITS
            },
            Limits {
                total_bytes: 11,
                ..LIMITS
            },
            Limits {
                message_bytes: 5,
                ..LIMITS
            },
        ] {
            assert_eq!(
                run(SUB, limits).unwrap_err().code(),
                Error::LimitExceeded.code()
            );
        }
        assert_eq!(
            run(
                Record {
                    at: Duration::ZERO,
                    ..SUB
                },
                LIMITS
            ),
            Err(Failure::TimeOrder { index: 1 })
        );
        for (record, error) in [
            (
                Record {
                    from: ServerToClient,
                    ..SUB
                },
                Error::WrongDirection,
            ),
            (Record { bytes: &[1], ..SUB }, Error::Truncated),
        ] {
            assert_eq!(run(record, LIMITS), Err(Failure::Codec { index: 1, error }));
        }
    }
}
