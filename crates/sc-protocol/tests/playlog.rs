use sc_protocol::{Error, playlog::split_envelope};

#[test]
fn opaque_payload_is_borrowed_and_never_rewritten() {
    let bytes = [&[0xa5; 16][..], &[0x1f, 0x8b, 0, 255], &[0x5a; 16]].concat();
    let envelope = split_envelope(&bytes, bytes.len()).unwrap();
    assert_eq!(envelope.encoded_log, &[0x1f, 0x8b, 0, 255]);
    assert_eq!(envelope.encoded_log.as_ptr(), bytes[16..].as_ptr());
    assert_eq!(
        split_envelope(&bytes, bytes.len() - 1),
        Err(Error::LimitExceeded)
    );
    for end in 0..32 {
        assert_eq!(split_envelope(&bytes[..end], 100), Err(Error::Truncated));
    }
    for offset in [0, 15, bytes.len() - 16, bytes.len() - 1] {
        let mut damaged = bytes.clone();
        damaged[offset] ^= 1;
        assert_eq!(split_envelope(&damaged, 100), Err(Error::InvalidLength));
    }
    let mut extra = bytes.clone();
    extra.push(0);
    assert_eq!(split_envelope(&extra, 100), Err(Error::InvalidLength));
}
