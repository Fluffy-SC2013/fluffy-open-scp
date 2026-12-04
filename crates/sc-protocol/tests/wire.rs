use Direction::{ClientToServer as C, ServerToClient as S};
use sc_protocol::{
    Error,
    checksum::ContentMd5,
    websocket::{Direction, Message, decode, encode},
};

#[test]
fn static_contract_vectors_cover_all_known_ids() {
    // Literal big-endian vectors derived from the statically recovered wire
    // fields, independently specified rather than produced by the encoder.
    let cases: Vec<(Direction, Message<'_>, Vec<u8>)> = vec![
        (
            C,
            Message::Subscribe { box_id: 0x12345678 },
            vec![1, 144, 18, 52, 86, 120],
        ),
        (
            C,
            Message::Unsubscribe { box_id: 42 },
            vec![1, 150, 0, 0, 0, 42],
        ),
        (
            S,
            Message::SubscribeReply {
                status: -1,
                box_id: 42,
            },
            vec![1, 145, 255, 0, 0, 0, 0, 0, 0, 0, 42],
        ),
        (
            S,
            Message::UnsubscribeReply {
                status: 0,
                box_id: -1,
            },
            vec![1, 151, 0, 255, 255, 255, 255, 255, 255, 255, 255],
        ),
        (
            S,
            Message::ServerDelta {
                delta_id: 7,
                box_uid: 42,
            },
            vec![1, 147, 0, 0, 0, 0, 0, 0, 0, 7, 0, 0, 0, 0, 0, 0, 0, 42],
        ),
        (
            S,
            Message::BoxUpdate { box_id: 42 },
            vec![2, 97, 0, 0, 0, 0, 0, 0, 0, 42],
        ),
        (C, Message::UiSend(b"{}"), vec![1, 197, 123, 125]),
        (S, Message::UiReceive(b"{}"), vec![1, 196, 123, 125]),
    ];
    for (direction, message, bytes) in cases {
        assert_eq!(decode(&bytes, direction, bytes.len()), Ok(message));
        assert_eq!(encode(message, direction, bytes.len()), Ok(bytes.clone()));
        assert_eq!(
            decode(&bytes, direction, bytes.len() - 1),
            Err(Error::LimitExceeded)
        );
        assert_eq!(
            encode(message, direction, bytes.len() - 1),
            Err(Error::LimitExceeded)
        );
        let wrong = if direction == C { S } else { C };
        assert_eq!(decode(&bytes, wrong, 100), Err(Error::WrongDirection));
        assert_eq!(encode(message, wrong, 100), Err(Error::WrongDirection));
        if !matches!(message, Message::UiSend(_) | Message::UiReceive(_)) {
            for end in 0..bytes.len() {
                assert_eq!(decode(&bytes[..end], direction, 100), Err(Error::Truncated));
            }
            let mut extra = bytes;
            extra.push(0);
            assert_eq!(decode(&extra, direction, 100), Err(Error::InvalidLength));
        }
    }
}

#[test]
fn opaque_bytes_and_extensions_are_lossless_and_known_ids_cannot_be_forged() {
    let bytes = [0xfe, 0xdc, 0, 0xff, b'{'];
    let message = Message::Unknown {
        id: 0xfedc,
        payload: &bytes[2..],
    };
    assert_eq!(decode(&bytes, S, 5), Ok(message));
    assert_eq!(encode(message, S, 5).unwrap(), bytes);
    assert_eq!(
        encode(
            Message::Unknown {
                id: 400,
                payload: &[]
            },
            C,
            10
        ),
        Err(Error::InvalidLength)
    );
    let ui = [1, 197, 0xff, 0, b'{', b'}'];
    assert_eq!(encode(decode(&ui, C, 100).unwrap(), C, 100).unwrap(), ui);
    assert_eq!(decode(&[1, 197], C, 2), Ok(Message::UiSend(&[])));
}

#[test]
fn content_md5_uses_exact_lowercase_hex() {
    let digest = [
        0xd4, 0x1d, 0x8c, 0xd9, 0x8f, 0x00, 0xb2, 0x04, 0xe9, 0x80, 0x09, 0x98, 0xec, 0xf8, 0x42,
        0x7e,
    ];
    let expected = "d41d8cd98f00b204e9800998ecf8427e";
    assert_eq!(ContentMd5::from_digest(digest).as_str(), expected);
    assert_eq!(
        ContentMd5::parse(expected).unwrap(),
        ContentMd5::from_digest(digest)
    );
    for invalid in [
        "1B2M2Y8AsgTpgAmY7PhCfg==",
        "D41D8CD98F00B204E9800998ECF8427E",
        "",
        "d41d8cd98f00b204e9800998ecf8427eg",
    ] {
        assert_eq!(ContentMd5::parse(invalid), Err(Error::InvalidChecksum));
    }
}
