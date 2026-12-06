use sc_protocol::server_delta::{
    Error, Limits, ObservedV4, decode_observed_v4 as decode, encode_observed_v4 as encode,
};

const LIMITS: Limits = Limits {
    max_bytes: 4096,
    max_items: 32,
};

fn fixture() -> Vec<u8> {
    let properties = [0x0e, 1, 0x24, 0x50, 0, 9, 0x80, 0, 0xff, 0xff, 0xff, 0xff];
    encode(
        &ObservedV4 {
            stamp: 4_938_930_845,
            properties_be: &properties,
            addons_be: &[1, 2, 3, 4],
            view_only_addons_be: &[5, 6, 7, 8],
            bytes_consumed: 0,
        },
        LIMITS,
    )
    .unwrap()
}

#[test]
fn preserves_scalar_bits_order_stamp_and_block_boundaries() {
    let one = fixture();
    assert_eq!(one.len(), 84);
    let two = [one.as_slice(), one.as_slice()].concat();
    let block = decode(&two, LIMITS).unwrap();
    assert_eq!(block.stamp, 4_938_930_845);
    assert_eq!(block.bytes_consumed, one.len());
    assert_eq!(&block.properties_be[8..], &[255; 4]);
    assert_eq!(block.properties_be.as_ptr(), two[32..].as_ptr());
    assert_eq!(encode(&block, LIMITS).unwrap(), one);
    assert_eq!(decode(&two[block.bytes_consumed..], LIMITS).unwrap(), block);
    for end in 0..one.len() {
        assert_eq!(decode(&one[..end], LIMITS), Err(Error::Truncated));
    }
}

#[test]
fn refuses_unsupported_schema_and_bad_markers() {
    let one = fixture();
    for offset in [0, one.len() - 1] {
        let mut bad = one.clone();
        bad[offset] ^= 1;
        assert_eq!(decode(&bad, LIMITS), Err(Error::InvalidMarker));
    }
    let mut bad = one.clone();
    bad[19] = 3;
    assert_eq!(decode(&bad, LIMITS), Err(Error::UnsupportedVersion(3)));
    bad = one.clone();
    bad[37] = 10;
    assert_eq!(
        decode(&bad, LIMITS),
        Err(Error::UnsupportedProperty {
            kind: 10,
            flags: 0x8000
        })
    );
    for (offset, error) in [
        (47, Error::UnsupportedMessages),
        (51, Error::UnsupportedPackages),
    ] {
        bad = one.clone();
        bad[offset] = 1;
        assert_eq!(decode(&bad, LIMITS), Err(error));
    }
}

#[test]
fn enforces_limits_and_checks_modified_blocks_before_writing() {
    let one = fixture();
    let block = decode(&one, LIMITS).unwrap();
    for limits in [
        Limits {
            max_bytes: one.len() - 1,
            ..LIMITS
        },
        Limits {
            max_items: 0,
            ..LIMITS
        },
    ] {
        assert_eq!(decode(&one, limits), Err(Error::LimitExceeded));
        assert_eq!(encode(&block, limits), Err(Error::LimitExceeded));
    }
    let mut bad = one.clone();
    bad[28..32].fill(255);
    assert_eq!(decode(&bad, LIMITS), Err(Error::LimitExceeded));
    let mut edited = block;
    edited.addons_be = &[0];
    assert_eq!(encode(&edited, LIMITS), Err(Error::InvalidLength));
    edited.addons_be = &[];
    edited.properties_be = &[0; 12];
    assert_eq!(
        encode(&edited, LIMITS),
        Err(Error::UnsupportedProperty { kind: 0, flags: 0 })
    );
}
