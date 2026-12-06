# sc-protocol

Transport-independent SimCity (2013) application protocol primitives. No runtime,
HTTP/WS client, filesystem, database, or game-install dependency. Available via
`openscp-sdk`'s optional `protocol` feature; existing default features are unchanged.

Implemented: bounded big-endian codecs for IDs 400/401/403/406/407/609/452/453,
explicit direction checking, borrowed opaque payloads and unknown IDs, and the
game's lowercase hexadecimal Content-MD5 representation (no hash calculation).
`citybox::decode_state_body` separately validates and decodes the first gzip
member of a CityBox state body, borrowing both the original member and the
remaining bytes. Callers set body and decoded-state size limits. The codec does
not validate the decoded EcoGame save or interpret subsequent delta bytes.
`playlog::split_envelope` checks the retail-observed A5/5A outer markers and
borrows the inner log bytes. It performs no decompression or action validation.

```rust
use sc_protocol::websocket::{decode, Direction, Message};
assert_eq!(decode(&[0x01, 0x90, 0, 0, 0, 42], Direction::ClientToServer, 1024).unwrap(),
           Message::Subscribe { box_id: 42 });
```

Pass complete unmasked application messages after transport reassembly. The
transport adapter must enforce its own frame/fragment/message limits before
buffering, support the inspected client's advertised WS version 8, and establish
cookie/session identity. This library performs none of those operations.

Fixed messages reject trailing bytes as a strict codec policy. UI payloads remain
opaque: no speculative JSON delimiter, UTF-8 normalization or schema is added.
Wire IDs retain their widths; downstream client paths may narrow them to 32 bits.

Evidence: `docs/re/simcity-multiplayer-api-census-20261203.md` and community brief.
No login schema, REST server, server-delta generator, multiplayer simulation or
save-import implementation is claimed. Play deltas must not be broadcast as
server deltas. Runtime game compatibility remains unverified.
