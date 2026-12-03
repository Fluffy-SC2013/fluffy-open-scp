#[cfg(feature = "distribution")]
#[test]
fn distribution_preserves_scmod_type_identity() {
    let digest: scmod::Sha256Digest = openscp_sdk::distribution::Sha256Digest::of(b"sdk");
    assert_eq!(digest, scmod::Sha256Digest::of(b"sdk"));
}

#[cfg(feature = "protocol")]
#[test]
fn protocol_facade_decodes_wire_input() {
    use openscp_sdk::protocol::websocket::{Direction, Message, decode};
    let message: sc_protocol::websocket::Message<'_> =
        decode(&[1, 144, 0, 0, 0, 42], Direction::ClientToServer, 6).unwrap();
    assert_eq!(message, Message::Subscribe { box_id: 42 });
}

#[cfg(feature = "save")]
#[test]
fn save_errors_compose_with_sdk_results() {
    fn inspect(bytes: &[u8]) -> openscp_sdk::Result<()> {
        openscp_sdk::save::Save::parse(bytes, Default::default())?;
        Ok(())
    }
    let error = inspect(&[]).unwrap_err();
    assert_eq!(error.code(), "save.truncated");
    assert!(std::error::Error::source(&error).is_some());
}

#[cfg(feature = "protocol")]
#[test]
fn protocol_error_preserves_code_and_source() {
    let error: openscp_sdk::Error = sc_protocol::Error::Truncated.into();
    assert_eq!(error.code(), "protocol.truncated");
    assert!(std::error::Error::source(&error).is_some());
}

#[cfg(feature = "distribution")]
#[test]
fn distribution_error_preserves_diagnostic() {
    let native = scmod::Manifest::from_slice(b"{}", &Default::default()).unwrap_err();
    let code = native.code;
    let error: openscp_sdk::Error = native.into();
    assert_eq!(error.code(), code);
    assert!(std::error::Error::source(&error).is_some());
}

#[cfg(all(feature = "save", feature = "properties"))]
#[test]
fn save_maps_agree_with_existing_subset_reader() {
    use openscp_sdk::{properties::region_state as legacy, save};
    // Synthetic bootstrap writer is a fixture producer only, never a save
    // rewrite path. Compare both parsers on an independently existing codec.
    let state = legacy::RegionState {
        version: 20,
        environment: 0x12345678,
        maps: vec![legacy::StateMap {
            id: 42,
            size: 2,
            values: vec![-10, 20, -30, 40],
        }],
        curves: vec![],
        units: vec![],
    };
    let bytes = legacy::write_state(&state).unwrap();
    let old = legacy::read_state(&bytes).unwrap();
    let view = save::Snapshot::parse(&bytes, Default::default()).unwrap();
    assert_eq!(view.header.environment, old.environment);
    assert_eq!(
        view.maps[0].values().collect::<Vec<_>>(),
        old.maps[0].values
    );
    assert!(!view.opaque_tail.is_empty());
}
