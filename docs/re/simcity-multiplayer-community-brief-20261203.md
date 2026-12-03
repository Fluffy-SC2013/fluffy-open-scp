# SimCity (2013) multiplayer compatibility research — community review request

Date: 3 December 2026

## Short Discord post

I'm investigating whether we can build a local/community multiplayer backend for SimCity (2013), potentially in Rust. I currently have no multiplayer-capable setup to test, so all findings below come from static analysis of existing client decompilation exports and earlier UI/resource inspection. No successful online login, city load, or two-client session has been demonstrated.

The client exposes HTTP/REST endpoints for users, city saves (“Boxes”), metadata and delta uploads/downloads, plus WebSocket subscriptions and notifications. The important limitation is that client-uploaded **play deltas and downloaded server deltas are different formats**. Play-log replay can reference a server delta by stamp and fail when that payload is missing. A simple relay is therefore not a demonstrated multiplayer solution.

New transport details: the inspected WebSocket implementation sends **Sec-WebSocket-Version: 8**, uses a shared cookie jar for the handshake, and validates the 101 response and SHA-1/Base64 accept key. Delta Content-MD5 uses **32 lowercase hexadecimal characters**, rather than Base64; the background download path compares this string directly.

We have enough evidence to start a protocol/storage prototype and offline fixtures. We still need login/session schemas, city claim/ownership rules, the save/recovery sequence, and especially the logic that produces target-city server deltas for cross-city services and trade.

Does anyone have previous protocol research, compatible server code, packet schemas, or sanitized historical captures? Most useful: a login-to-city-load sequence, a save/reload sequence with matching state/play/server delta files, and a two-city trade/service example showing both directions. Static findings or corrections are equally useful; nobody needs to launch the game just to contribute.

Please include the client build/version and explain whether evidence is static or from an actual session. Remove credentials, auth tickets, session/cookie values and personal information from captures, while keeping field names, lengths and consistent placeholder IDs. I'm looking for protocol compatibility research, not account credentials or authorization bypasses.

## Investigation method and limits

We follow request construction → common request headers → response handling → local persistence → simulation consumer. For WebSockets, we follow handshake construction/validation separately from application message encoding and dispatch. For deltas, we distinguish local storage chunks, HTTP body bytes, decoded simulation records, and stamps used during replay.

The main input is an existing CodeDumper export under `SimCity2013-source-tree/src`, not original server source. Function addresses below are the export's EAs, not universal offsets for every client version. Decompiled types and virtual-call signatures can be wrong. We preserve source snapshots and SHA-256 manifests locally, but have not established that every export matches the executable of every available installation.

An endpoint string establishes a candidate, not a working service. A response parser establishes what this client expects on that path, not the full official server contract. No client launch, network request, configuration change, or server implementation was performed in these passes.

## What we can start implementing now

These are implementable prototype components, not claims of completed or game-validated functionality.

| Component | Static basis | Remaining qualification |
|---|---|---|
| Configurable service endpoints | Existing census identifies `scWorldRest`, `scWorldGame`, `scWorldSocket`; preference values use hex/XOR encoding | Endpoint configuration alone does not establish online-mode startup or TLS compatibility |
| HTTP request/response skeleton | Concrete transactions exist for Box/state downloads, metadata writes, delta lists and binary uploads/downloads | Full login/region schemas and required startup ordering remain incomplete |
| Durable delta receiver | Upload stream boundaries, tick parameter, retry and successful-upload cleanup are visible | Official conflict/locking/rollback policies are unknown |
| WebSocket application codec | Big-endian message IDs: client 400/406/453; server 401/407/403/609/452 | Reconnection, handshake version compatibility and identity binding need fixture/runtime validation |
| Binary fixtures and inspectors | Separate play/server formats and server-delta reader/writer are available | Property-list encoding, compression and all action semantics are not yet reconstructed end to end |

For storage, acknowledging only after durable preservation and handling identical retries idempotently is our proposed design. It is not a recovered official rule. Store Box ID, upload tick, download delta ID, payload stamp and body hash separately until their relationships are established.

## Observations with concrete evidence

### HTTP identity headers

`SP/cNetManager/AddActiveTransaction.c`, EA `0x44F3D0`, adds `Accept-Language` and, when nonempty, `User-ID`, `X-Machine-ID`, `X-Build-ID`, and `X-SimCity-Ajax-Cookie: sessionid=<value>` before dispatch. This function does not add a separate `sessionid` header. UI requests and WebSocket handshakes must be examined separately.

### WebSocket handshake: version 8 and ordinary cookies

`SP/cWebSocketClient/HandshakeWriteHeader.c`, EA `0x489320`, constructs a GET upgrade request with `Upgrade: websocket`, `Connection: Upgrade`, `Sec-WebSocket-Key`, optional `Sec-WebSocket-Protocol`, and **`Sec-WebSocket-Version: 8`**. It builds the request target from the URL, using `/` for an empty path in the direct connection branch.

It explicitly calls `cCookieHandler::AddCookiesToHeaders` with the URL host and path. That helper, EA `0x451800`, selects stored cookies and constructs a `Cookie` header. Thus the cookie-jar connection is now directly established, rather than inferred from manager initialization. The exact session cookie name, domain/path attributes issued at login, and contents are still unknown.

`HandshakeValidate.c`, EA `0x487390`, requires HTTP 101, rejects a `Connection` value beginning with `close`, and checks `Sec-WebSocket-Accept` against Base64(SHA1(key + protocol GUID)). `HandshakeReceive.c` also feeds response headers back into the cookie handler.

`CreateHeader.c`, EA `0x484F50`, sets the outgoing mask bit and prepares short/extended frame lengths; `EncodeDataToBuffer.c` applies the mask. This is evidence for familiar WebSocket framing, but **does not prove a library accepting only version 13 will interoperate**. Version acceptance should be an explicit compatibility check. We have not tested any server library.

### MD5 and local-versus-wire boundaries

`GB/MD5HashAsString.c`, EA `0x5EB5C0`, formats each digest byte with `%.2x`. The upload task hashes and sends a bounded data substream, excluding the local play-chunk's 14-byte wrapper.

The additional download trace is `GB/cDeltaManager/ServerDeltaDownloadFinished.c`, EA `0x5E1AB0`, which stores the received MD5 string, followed by `cServerDeltaDownloadTask/Process.c`, EA `0x5E6750`, state 8. That state calculates MD5 over the downloaded chunk's data view and compares the resulting string directly to `mMD5Result`; equality advances to state 9, while mismatch enters state 5. In combination with `cServerGetDeltaTransaction/HandleResult.c`, this establishes a background-download path requiring the matching lowercase hex `Content-MD5`, rather than merely observing a header name. Other direct-download paths may differ.

### Save recovery is more than blob forwarding

`GB/cEcoGame/ApplyDeltaToStateInternal.c`, EA `0x610FB0`, reads play-log markers, decompresses the stream and checks script identity. Its `kLogActionApplyServerDelta` branch looks up a server delta by stamp and returns 7 when a required nonzero stamp cannot be satisfied.

`GB/cEcoServerDelta/Read.c` / `Write.c`, EAs `0x638EE0` / `0x637930`, describe a separate versioned payload containing stamp, properties, messages, resource packages and add-ons. `AttachServerDelta.c`, EA `0x60AD50`, rejects zero stamps and duplicate stamps already in its pending queue. This is not proof of permanent exactly-once processing.

Successful uploads can mark local chunks as sent and purge local storage (`cDeltaUploadTask/Process.c`, EA `0x5E4FD0`). A backend that acknowledges and discards uploads could therefore destroy the only available recovery history.

### Transaction success needs careful tracing

`SP/cNetManager/HandleTransactionResult.c`, EA `0x44FFE0`, uses the transaction handler's boolean result to select transaction success/failure notifications. The relevant `anonymous/cUploadDataTransaction/HandleResult__2.c`, EA `0x5DA630`, in namespace `0xa23e81cb`, returns success only for resultCode 0. A similarly named function in namespace `0x53235441` behaves differently; matching names alone is unsafe. The complete HTTP-status/transport-result mapping remains unresolved.

## What still needs reconstruction or external evidence

1. **Login and session establishment:** exact `login.json` / `nlogin.json` request and response schemas; cookies and how REST identity becomes WS identity; initial request ordering. These endpoints remain candidates from the initial census, not fully recovered login contracts.
2. **City lifecycle:** region creation, city claim/release/ownership, active-city conflicts, initial EGB/bootstrap generation, and normal exit/recovery behavior.
3. **Server-side simulation contracts:** how play uploads produce destination-city server deltas for services, commuting, gifts/trade and regional projects; what is authoritative and how values are validated.
4. **History management:** tick ordering, stamp allocation, retry identity, state compaction, retained server-delta dependencies, rollback and crash recovery.
5. **Client compatibility:** build-dependent differences, actual version-8 handshake acceptance, TLS requirements, online-mode gating, and which peripheral responses are mandatory before city load.

We can continue static work on handshake/frame edge cases, compression/property serialization, UI session setup, trade producers/consumers and bootstrap call chains. Community help is especially valuable for official server behavior absent from the client, historical observations, and independent confirmation of decompiler ambiguities. Missing runtime evidence does not require stopping static analysis.

## Most useful community contributions

- Existing emulator/server repositories, old protocol notes, endpoint schemas, or corrections with function/build references.
- Sanitized historical login/WS handshake exchanges, preserving cookie names, attribute structure, HTTP statuses and request ordering.
- A matching recovery fixture: initial state, subsequent play delta, referenced server delta, their tick/ID/stamp relationships, plus the observed save/reload outcome.
- A minimal cross-city example with sender action, receiver result, both request/notification sequences and corresponding binary payloads.
- Explicit negative evidence: what a known client does when a required delta is absent, a hash differs, or another player already owns/occupies a city.

For any contribution, please state client build, online/offline mode, evidence origin, exact action, and observed result. Consistent replacement IDs preserve relationships without exposing account details. Binary anonymization can break checksums or lengths, so describe any edits and distinguish original hashes from sanitized-file hashes.

Our current conclusion is limited: **a protocol/storage prototype is feasible to begin; working single-client recovery and full multiplayer are not yet established.**
