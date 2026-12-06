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
`playlog::read_v29_header` reads the fixed header and parallel add-on arrays from
already-decompressed v29 bytes, with an explicit add-on limit. Unknown versions
are rejected. Actions are borrowed without interpretation. The layout comes
from a retail v29 writer and reader, with a real 164-byte header verified through
the SDK. A later retail upload validates a bounded 64-action prefix; full-stream
replay remains unverified.
The v29 action-header reader handles the post-v27 data2 sentinels (254/255).
`read_v29_server_delta_reference` reads action 25 with a 64-bit stamp, only at
an action boundary established by the caller. Other action payload lengths are
not yet decoded. `read_v29_delivery_target` reads action 28's destination unit
slot and sink index; transaction identity remains in header data1, and target
validity requires simulation state. `read_v29_known_prefix` reads consecutive
actions 0/1/2/3/23/25/28/34,
with an action-count limit and explicit stop before an unsupported action.
It inspects serialized bytes only and performs no simulation or replay.
`read_v29_rule_run_state` borrows the selected-ID array with a caller-provided
count limit. In v29, action 2 selects the current unit for later rule actions;
the prefix reader records bytes and does not execute that state transition.

`server_delta::decode_observed_v4` reads one marker-wrapped block from the
observed retail subset: u64 stamp, kind-9/flags-0x8000 scalar properties,
empty messages/packages, add-ons and view-only add-ons. Arrays borrow original
bytes and preserve ordering and scalar bits. Limits apply per block and per
array; `bytes_consumed` lets callers advance through concatenated blocks.
`encode_observed_v4` checks the same subset and limits before writing. Unknown
versions, property variants and nonempty messages/packages return distinct
errors. Eleven real blocks round-trip byte-identically through the public SDK,
including reconstructing their original CityBox response. This does not apply
changes, validate stamp eligibility, allocate stamps or implement trade rules.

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
