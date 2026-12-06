//! Local fixture check through the public SDK; no network or game access.
use openscp_sdk::protocol::{
    citybox,
    server_delta::{Limits, decode_observed_v4, encode_observed_v4},
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args()
        .nth(1)
        .ok_or("expected CityBox response path")?;
    let bytes = std::fs::read(path)?;
    let state = citybox::decode_state_body(&bytes, 16 * 1024 * 1024, 32 * 1024 * 1024)?;
    let tail = state.tail;
    let limits = Limits {
        max_bytes: 1024 * 1024,
        max_items: 4096,
    };
    let mut cursor = 0;
    let mut blocks = 0;
    let mut rebuilt = Vec::new();
    while cursor < tail.len() {
        let block = decode_observed_v4(&tail[cursor..], limits)?;
        let encoded = encode_observed_v4(&block, limits)?;
        assert_eq!(encoded, tail[cursor..cursor + block.bytes_consumed]);
        println!(
            "block={blocks} stamp={} bytes={} properties={} addons={} view_only={}",
            block.stamp,
            block.bytes_consumed,
            block.properties_be.len() / 12,
            block.addons_be.len() / 4,
            block.view_only_addons_be.len() / 4
        );
        cursor += block.bytes_consumed;
        rebuilt.extend(encoded);
        blocks += 1;
    }
    if blocks == 0 {
        return Err("no delta blocks found".into());
    }
    assert_eq!(rebuilt, tail);
    let mut body = bytes[..bytes.len() - tail.len()].to_vec();
    body.extend(rebuilt);
    assert_eq!(body, bytes);
    println!(
        "PASS: {blocks} blocks, {} tail bytes, full HTTP body byte-identical (no simulation)",
        tail.len()
    );
    Ok(())
}
