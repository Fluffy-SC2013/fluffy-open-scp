use sc_protocol::citybox::{Error, decode_state_body};

const STATE: &[u8] = &[
    31, 139, 8, 0, 0, 0, 0, 0, 2, 255, 75, 76, 74, 6, 0, 194, 65, 36, 53, 3, 0, 0, 0,
];

#[test]
fn first_member_preserves_all_following_bytes() {
    // A second valid member verifies that decoding does not merge members.
    let suffix = [STATE, &[0x69, 0x96]].concat();
    let input = [STATE, suffix.as_slice()].concat();
    let state = decode_state_body(&input, input.len(), 3).unwrap();
    assert_eq!(state.gzip_state, STATE);
    assert_eq!(state.decoded_state, b"abc");
    assert_eq!(state.tail, suffix);
    assert!(
        decode_state_body(STATE, STATE.len(), 3)
            .unwrap()
            .tail
            .is_empty()
    );
}

#[test]
fn rejects_each_limit_and_gzip_corruption() {
    assert!(matches!(
        decode_state_body(STATE, STATE.len() - 1, 3),
        Err(Error::BodyLimitExceeded)
    ));
    assert!(matches!(
        decode_state_body(STATE, STATE.len(), 2),
        Err(Error::StateLimitExceeded)
    ));
    for length in 0..STATE.len() {
        assert!(
            matches!(
                decode_state_body(&STATE[..length], STATE.len(), 3),
                Err(Error::InvalidGzip(_))
            ),
            "length {length}"
        );
    }
    for index in [STATE.len() - 8, STATE.len() - 4] {
        let mut damaged = STATE.to_vec();
        damaged[index] ^= 1;
        assert!(matches!(
            decode_state_body(&damaged, STATE.len(), 3),
            Err(Error::InvalidGzip(_))
        ));
    }
}
