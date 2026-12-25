# traffic64 private protocol, version RT64

The optional Windows AMD64 executable owns its graph, sparse route arena, heaps and lane reservations in offline RT64 mode. EA37 uses a separate anonymous section and does not submit RT64 commands. The 32-bit static library is unchanged. Build the worker using the x86_64-pc-windows-msvc toolchain with cargo build --release --locked --bin traffic64. A non-AMD64 build exits with code 64.

Use a dedicated pair of anonymous pipes, one outstanding transaction at a time. All values are little-endian u32 unless marked u64 or IEEE f32. No native pointers cross the boundary. The 28-byte header contains the four bytes RT64, operation, topology epoch (u64), sequence number (u64), payload byte length. The reply substitutes status (0 success, 1 rejected) for operation and echoes both identities. Check both before using a reply. Reject stale responses after a city switch, road edit, cancellation or owner change. Framing errors and truncated frames end the session. Discard unfinished results on EOF. Maximum input is 64 MiB.

A new world requires a strictly higher epoch. Successful messages in the same world require strictly increasing positive sequence numbers. Pool and lane generations are the successful creation message's sequence. Replacing a world invalidates all children. A slot may be reused only after retirement. A worker restart requires a full snapshot.

An edge is twice its road ID plus the departure side. Reverse an edge with XOR 1. Preserve list and adjacency order. Use 0xffffffff for a missing head. Supply only live roads, with any remapping held by the owner for that epoch. The owner decides eligibility, turn masks and safe points. The worker never executes host callbacks.

| Op | Payload | Result |
|---|---|---|
| 1 | Road, junction and slot counts, route arena budget in bytes (u64), one [start0,start1,next0,next1,penalty f32] per road and [head,allowReturn] per junction | 64 |
| 2 | Slot and one [travel f32, demand, policy] per edge. Policy bit 0 enables this direction and bit 1 borrows opposite demand if empty. | Slot byte offset (u64), initial queue depth |
| 3 | Slot, generation (u64), step budget, edit count, query count, [edge,travel f32,demand] edits, edge IDs | Steps, pending queue depth, [g f32,rhs f32] per query. Zero pending means settled. |
| 4 | Directed link count, then per link [edge,lane count,length f32], [start f32,end f32] per lane, vehicle count and [position f32,lateral f32] per ordered occupant. | Empty. Clears reservations. |
| 5 | Lane generation (u64), count, [vehicle incarnation u64,edge,stock lane,eligible lane mask,action] per request. Actions 0 plan, 1 consume, 2 cancel. | Lane index or 0xffffffff for cancellation |
| 6 | Slot and generation (u64) | Empty. Decommit slot. |
| 7 | Empty | Empty. Retire world. |
| 8 | Slot, generation (u64), mode. Mode 0 queries. Mode 1 replaces membership with a sink key limit, row count, then [edge,number of keys,keys...] per nonempty row. | Up to two reachable positive-demand edges, first in each direction |
| 9 | Slot, generation (u64), count and incoming edge IDs | Count and [edge,g f32] pairs for each requested edge, in native adjacency order |
| 10 | Slot, queue depth, then [key f32, rank, g f32, rhs f32, travel f32, demand, policy] in directional ID order | Offset (u64), depth. Non-mutating failure for holes, duplicate/out-of-range ranks, invalid heap order, disabled queued nodes or malformed inputs. |
| 11 | Slot, generation (u64), state revision (u64), first edge, count 1..4096 | Queue depth, [key f32, rank, g f32, rhs f32] per requested edge. Discard the whole partial checkpoint on revision rejection. |
| 12 | Pool count 1..1024, [slot, generation (u64), pop budget] per distinct independent pool, total budget at most 2000000 | Ordered [pops, remaining depth] per pool. All descriptors are checked before advancing the first pool. |

Rank 0xffffffff denotes an unqueued edge. Ranks encode the entire original heap array, including tie order. The creator sequence sets both generation and revision. An accepted operation 3 with edits or nonzero budget or operation 12 with a nonzero pool budget advances the affected revision to the request sequence. Even a re-keyed root consumes one pop. Topology, liveness and turn policies must remain stable for the epoch. Import does not include sink membership. Restore it separately using operation 8 before destination queries. The detached owner tests use only two-way links with matching policies. Never free an engine buffer through the fixture allocator.

The arena uses a 64 KiB minimum, power-of-two slot stride, at most 16 GiB reserved. The configured budget charges whole strides for occupied slots only. It is not a process-wide memory limit. Topology, staging, queues and traffic use separate allocations. Replace the world to change topology or direction policy. Operation 2 starts cold. Operation 10 preserves partially processed two-way queues. Keep the source authoritative until acknowledgement and revalidation. Avoid synchronous per-vehicle requests in a frame loop.

## EA39 bounded propagation

The --ea39 invocation preserves the EA37 prefix and appends sixteen 27,658-word slots. The ready word is 0x39365452. Each slot contains eight header words (state, epoch, pool, road count, junction count, submission tick, initial depth, budget), 1024 road records of 16 words, 512 junction records of six words, consumed budget and final depth, then 2048 four-word node results. All identifiers in a junction are local directional indices. The x86 producer owns states 0, 2 and 3, the x64 worker owns state 1. A failed solve releases state 3 without publishing a partial heap.

The worker restores the original rank order, advances at most 1000 pops and stops before an uncovered junction. For increases it requires the opposite junction too. The host checks the complete ordered input again before using any result and keeps the live arrays available to native readers. The independent RT64 ownership benchmark remains separate.
