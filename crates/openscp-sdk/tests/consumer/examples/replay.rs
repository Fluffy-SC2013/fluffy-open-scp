use openscp_sdk::{
    protocol::websocket::{Direction::*, Message::*, encode},
    replay::*,
};
use std::time::Duration;
fn main() {
    let messages = [
        (ClientToServer, Subscribe { box_id: 7 }),
        (
            ServerToClient,
            SubscribeReply {
                status: 0,
                box_id: 7,
            },
        ),
        (
            ServerToClient,
            ServerDelta {
                delta_id: 10,
                box_uid: 7,
            },
        ),
        (
            ServerToClient,
            Unknown {
                id: 65530,
                payload: b"extension",
            },
        ),
    ];
    let bytes = messages.map(|(from, m)| encode(m, from, 128).unwrap());
    let records = bytes.iter().enumerate().map(|(i, b)| Record {
        at: Duration::from_millis(i as u64),
        from: messages[i].0,
        bytes: b,
    });
    let count = play(
        records,
        Limits {
            messages: 4,
            total_bytes: 512,
            message_bytes: 128,
        },
        |i, r, m| {
            assert_eq!(m, messages[i].1);
            assert_eq!(encode(m, r.from, 128).unwrap(), r.bytes);
            println!("{i} {:?} {m:?}", r.from);
        },
    )
    .unwrap();
    assert_eq!(count, 4);
}
