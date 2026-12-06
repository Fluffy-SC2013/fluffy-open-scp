use sc_protocol::{Error, playlog::split_envelope};

#[test]
fn delivery_target_preserves_fields_and_next_action_boundary() {
    use sc_protocol::playlog::{
        PrefixStop, read_v29_delivery_target as read, read_v29_known_prefix,
    };
    let mut bytes = vec![0xdc, 0xfe, 0xff, 0xfe];
    bytes.extend(70000i32.to_be_bytes());
    bytes.extend((-2i32).to_be_bytes());
    bytes.extend(12345i32.to_be_bytes());
    bytes.extend(7i32.to_be_bytes());
    let parsed = read(&bytes).unwrap();
    assert_eq!((parsed.header.data1, parsed.header.data2), (70000, -2));
    assert_eq!((parsed.unit_slot, parsed.sink_index), (12345, 7));
    assert_eq!(parsed.bytes_consumed, 20);
    for end in 0..20 {
        assert_eq!(read(&bytes[..end]), Err(Error::Truncated));
        assert!(read_v29_known_prefix(&bytes[..end], 10).is_err() || end == 0);
    }
    bytes.extend([0xc4, 0, 0, 0]);
    let prefix = read_v29_known_prefix(&bytes, 10).unwrap();
    assert_eq!(prefix.bytes_consumed, 20);
    assert_eq!(prefix.stop, PrefixStop::UnsupportedAction(4));
    bytes[0] = 0xdb;
    assert_eq!(read(&bytes), Err(Error::InvalidLength));
}

#[test]
fn rule_run_state_and_unit_selector_preserve_action_boundaries() {
    use sc_protocol::playlog::{PrefixStop, read_v29_known_prefix, read_v29_rule_run_state};
    let state: Vec<u8> = [3u32, u32::MAX, 7, 2, 100, 200]
        .into_iter()
        .flat_map(u32::to_be_bytes)
        .collect();
    let parsed = read_v29_rule_run_state(&state, 2).unwrap();
    assert_eq!(
        (
            parsed.apply_count,
            parsed.max_apply,
            parsed.max_possible_map_apply
        ),
        (3, -1, 7)
    );
    assert_eq!(parsed.selected_ids_be, &state[16..]);
    assert_eq!(
        read_v29_rule_run_state(&state, 1),
        Err(Error::LimitExceeded)
    );
    for end in 0..state.len() {
        assert_eq!(
            read_v29_rule_run_state(&state[..end], 2),
            Err(Error::Truncated)
        );
    }
    let mut actions = vec![0xc2, 0, 0, 9, 0xc1, 0, 0, 2];
    actions.extend(&state);
    actions.extend([0xc3, 0, 0, 0, 0, 0, 0, 2, 0xc4, 0, 0, 0]);
    let prefix = read_v29_known_prefix(&actions, 8).unwrap();
    assert_eq!(
        prefix
            .actions
            .iter()
            .map(|a| a.header.id)
            .collect::<Vec<_>>(),
        [2, 1, 3]
    );
    assert_eq!(prefix.bytes_consumed, 40);
    assert_eq!(prefix.stop, PrefixStop::UnsupportedAction(4));
}

#[test]
fn known_prefix_stops_before_unsupported_action_and_honors_limit() {
    use sc_protocol::playlog::{PrefixStop, read_v29_known_prefix as read};
    let mut bytes = vec![0xd7, 2, 0, 7, 0xc0, 0, 0, 10, 0xd9, 0, 0, 0];
    bytes.extend(4_938_930_845u64.to_be_bytes());
    bytes.extend([0xc4, 0, 0, 4, 0xff, 0xff, 0xff, 0xff]);
    let parsed = read(&bytes, 10).unwrap();
    assert_eq!(parsed.bytes_consumed, 20);
    assert_eq!(parsed.stop, PrefixStop::UnsupportedAction(4));
    assert_eq!(parsed.actions.len(), 3);
    assert_eq!(parsed.actions[2].server_delta_stamp, Some(4_938_930_845));
    let limited = read(&bytes, 1).unwrap();
    assert_eq!(limited.bytes_consumed, 4);
    assert_eq!(limited.stop, PrefixStop::ActionLimit);
    assert_eq!(read(&bytes[..19], 10), Err(Error::Truncated));
    let complete = read(&bytes[..20], 10).unwrap();
    assert_eq!(complete.stop, PrefixStop::EndOfInput);
    assert_eq!(read(&[], 0).unwrap().bytes_consumed, 0);
}

#[test]
fn sink_rule_attachment_has_no_extra_serialized_payload() {
    use sc_protocol::playlog::{PrefixStop, read_v29_known_prefix};
    let bytes = [0xe2, 2, 0, 7, 0xc4, 0, 0, 4];
    let parsed = read_v29_known_prefix(&bytes, 2).unwrap();
    assert_eq!(parsed.bytes_consumed, 4);
    assert_eq!(parsed.actions[0].header.id, 34);
    assert_eq!(parsed.stop, PrefixStop::UnsupportedAction(4));
}

#[test]
fn v29_server_delta_reference_preserves_64_bit_stamp() {
    use sc_protocol::playlog::read_v29_server_delta_reference as read;
    let mut bytes = vec![0xd9, 0, 0, 0];
    bytes.extend(4_938_930_845u64.to_be_bytes());
    bytes.extend([0, 0, 0, 0]);
    let reference = read(&bytes).unwrap();
    assert_eq!(reference.stamp, 4_938_930_845);
    assert_eq!(reference.bytes_consumed, 12);
    for end in 0..12 {
        assert_eq!(read(&bytes[..end]), Err(Error::Truncated));
    }
    bytes[0] = 0xd8;
    assert_eq!(read(&bytes), Err(Error::InvalidLength));
}

#[test]
fn v29_data2_uses_new_sentinels_not_legacy_62_and_63() {
    use sc_protocol::playlog::read_v29_action_header as read;
    for value in [0, 61, 62, 63, 64, 253] {
        let word = 0xc0000000u32 | ((value as u32) << 16) | 42;
        let parsed = read(&word.to_be_bytes()).unwrap();
        assert_eq!(
            (parsed.id, parsed.data1, parsed.data2, parsed.bytes_consumed),
            (0, 42, value, 4)
        );
    }
    let mut bytes = 0xc1fefffeu32.to_be_bytes().to_vec();
    bytes.extend((-123i32).to_be_bytes());
    bytes.extend(999i32.to_be_bytes());
    let parsed = read(&bytes).unwrap();
    assert_eq!(
        (parsed.id, parsed.data1, parsed.data2, parsed.bytes_consumed),
        (1, -123, 999, 12)
    );
    for end in 0..12 {
        assert_eq!(read(&bytes[..end]), Err(Error::Truncated));
    }
    let parsed = read(&0xc2ffffffu32.to_be_bytes()).unwrap();
    assert_eq!(
        (parsed.data1, parsed.data2, parsed.bytes_consumed),
        (-1, -1, 4)
    );
    for word in [0x40000000u32, 0x5a5a5a5a, 0xef000000, 0xff000000] {
        assert_eq!(read(&word.to_be_bytes()), Err(Error::InvalidLength));
    }
}

#[test]
fn v29_header_has_parallel_addon_arrays_and_opaque_actions() {
    use sc_protocol::playlog::{HeaderError, read_v29_header};
    let words = [29u32, 0x12345678, 42, 900, 2, 0x11111111, 0x22222222, 3, 7];
    let mut bytes: Vec<u8> = words.into_iter().flat_map(u32::to_be_bytes).collect();
    bytes.extend([0xc0, 0, 0, 1]);
    let header = read_v29_header(&bytes, 2).unwrap();
    assert_eq!(
        (header.script_id, header.script_version, header.sim_ticks),
        (0x12345678, 42, 900)
    );
    assert_eq!(header.addon_ids_be, &bytes[20..28]);
    assert_eq!(header.addon_versions_be, &bytes[28..36]);
    assert_eq!(header.actions, &[0xc0, 0, 0, 1]);
    assert_eq!(
        read_v29_header(&bytes, 1),
        Err(HeaderError::AddonLimitExceeded)
    );
    for end in 0..36 {
        assert_eq!(
            read_v29_header(&bytes[..end], 2),
            Err(HeaderError::Truncated)
        );
    }
    bytes[3] = 24;
    assert_eq!(
        read_v29_header(&bytes, 2),
        Err(HeaderError::UnsupportedVersion(24))
    );
}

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
