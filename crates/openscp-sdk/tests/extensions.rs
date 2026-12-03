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
