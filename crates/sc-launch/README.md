# sc-launch

Explicit SimCity launch plans with no shell, game discovery or implicit startup.
The host supplies an absolute installed `SimCity.exe` path and chooses a target.
The working directory is the executable's parent, and arguments are separate OS
strings. `LaunchPlan::command` is inspectable; only `spawn` starts a process, on
Windows. Library construction, tests and documentation examples launch no game.

```rust
use sc_launch::{BoxId, LaunchPlan, Options, Target};
fn plan(executable: std::path::PathBuf, city_box_id:u64) -> Result<LaunchPlan, sc_launch::Error> {
    LaunchPlan::direct(executable, Target::LoadBox(BoxId::try_from(city_box_id)?), Options::default())
}
```

Targets are main menu, `-loadBox <id>`, and `gb:loadbox/<id>`. Optional `-noUpdates`
and `-userID` are explicit. IDs must be nonzero u32 because downstream client
paths narrow them; a city's metadata Box ID is used, not its slot UID. The same
plan can start a second process: the inspected game implements its own single-
instance command forwarding. Neither spawn success nor the second process's exit
proves successful forwarding or city loading.

`OfficialClientUri` constructs `Origin://launchgame/<contentId>` for a host-owned
OS URI handler. It makes no claim about current EA app URI registration and does
not guess a product ID. Direct startup does not bypass official authorization:
the supplied installation must already support the chosen startup route. A DLL
filename alone is not reliable installation classification. No client files,
updates, launchers, DLLs, preferences or authorization mechanisms are modified.

Evidence: supplied launch investigation and local ProcessCommandLine /
LoadRegionGame decompilation. `-loadBox` can enter the REST region lookup path;
offline localization of that request remains unverified. No runtime direct-city
acceptance has been performed. Arbitrary command-line strings, .gbs scripts and
experimental EGB cheat loading are not exposed as stable SDK launch targets.

## Read-only Windows process detection and observation time

Use `ProcessScanner::for_installation(absolute_root)?.ensure_stopped()` before
changing an installation's packages or metadata. Only processes under that
canonical directory count; a sibling directory with the same name prefix does
not match. This includes SimCity-prefixed renamed map runtimes. Processes from
another installation do not block writes. Unknown identities remain Unknown
and block mutation with `launch.process_identity_unknown`, separately from
`launch.game_running`. No automatic fallback to a global filename check exists.

`ProcessScanner::for_executable(absolute_exe)` supports exact matching of an
explicit renamed runtime. All enumeration, path classification, creation-time
identity and write-protection decisions belong to the SDK; consumers should not
reimplement them. Native queries resolve EA process paths omitted by CIM.

`process::ProcessScanner::new(absolute_executable)?.scan()` detects the selected
installation, including an already-running instance and a process started by an
official client. It does not depend on the Child returned by launch (which may
exit after forwarding). It enumerates SimCity.exe using native Windows APIs and
matches executable paths, returning PID and creation timestamp for each match.
PID plus creation time identifies an instance across PID reuse. Path comparison
canonicalizes when possible, handles extended-path prefixes, slash variants and
ASCII case. It does not identify arbitrary hard-link aliases as the same install.

States are Running, NotRunning and Unknown. Unreadable paths/creation times remain
unresolved candidates; an empty successful enumeration means NotRunning.
Enumeration and timeout failures return Error, never NotRunning.
An absent configured executable returns MissingExecutable instead of a false stop.
The scanner uses query-only Windows handles and has no helper process,
persistent service, background polling or game-start side effects. Scanner
errors retain the launch.io code and underlying I/O source. Non-Windows hosts
return UnsupportedHost.

The default deadline is 30 seconds.
`scanner.with_timeout(Duration::from_secs(5))?` lets hosts choose a shorter bound;
allowed deadlines are greater than zero and at most 60 seconds. Run scanning on
a worker thread/task, with no overlapping scans. A timeout is a scan
failure, not evidence that the game stopped; pass it to the timer as None.

`GameProcess::runtime_at(epoch_ms)` gives OS lifetime including menus, pause and
background time. It is not active simulation time or a claim of launcher origin.
For launcher-owned accounting, explicitly begin a `PlayTimeTracker` session when
the host starts or attaches to a game. Feed monotonic elapsed times after each
poll; pass None for scan failures. Choose a poll interval around 2 seconds and a
maximum gap appropriate for it, e.g. 10 seconds.

```rust
use sc_launch::process::{ProcessScanner, PlayTimeTracker};
use std::time::{Duration, Instant};
fn poll_once(exe: std::path::PathBuf) -> Result<(), sc_launch::Error> {
    let scanner = ProcessScanner::new(exe)?;
    let session_start = Instant::now();
    let mut tracker = PlayTimeTracker::new(Duration::from_secs(10));
    let scan = scanner.scan();
    tracker.observe(session_start.elapsed(), scan.as_ref().ok())?;
    // Retain scanner/tracker/session_start in the host and poll again later.
    // Persist tracker.observed_running.as_millis() if desired; SDK stores no data.
    Ok(())
}
```

Only intervals with a shared process instance at both endpoints are credited,
once even if several matching processes overlap. Unknown scans, startup/exit
boundaries, restart boundaries and gaps beyond max_gap accumulate in `unverified`.
Stopped-to-stopped short intervals count as neither played nor unverified.
Clock reversal is rejected without changing the previous observation. Long gaps
are conservatively unverified, avoiding unsupported credit during host sleep or
launcher suspension. Very short complete sessions between polls can be missed.
Polling cannot supply exact exit timestamps; host persistence and attribution to
the launcher's own sessions remain host responsibilities.

Read-only diagnostic: `cargo run -p sc-launch --example scan_processes -- <SimCity.exe>`.
Tests launch no game. Native tests enumerate their own test process; actual game
startup/exit acceptance requires a user-started session.

## Single-launch capability selection

Use `LaunchIntent::new` for a host-approved absolute executable and working
directory, or convert an existing `&LaunchPlan`. Keep the normal installation
and save checks in the host. `inspect` reads the entry image architecture.
The host supplies observed game build, execution architecture, graphics,
libraries and interface versions through `RuntimeEvidence`. Leave unknowns
empty. Never infer support from an executable name or a nearby library.

For enhanced launches, supply the verified **target game** identity in
`RuntimeEvidence::build` even when the selected entry is a launcher. Record
each provider revision with `set_adapter_revision(capability_id, revision)`
in both the validation profile and the independently observed evidence.
The `openscp.adapter:` prefix in `libraries` is reserved for these records.
Older profiles missing either value must be revalidated. Until then,
negotiation leaves the capability disabled. A timestamp alone cannot
authorize an enhancement.

Use `CapabilityOffer::check_profile` for offline comparisons and
`SessionPlan::profile_mismatches` for per-capability diagnostics. Simulated
host, Wine and bundle cases exercise matching rules only. Platform support
requires separate live process and usage evidence.

Pass trusted offers to `negotiate`. Each offer carries the profile recorded
during validation for that adapter revision. Do not mark the current profile
as verified simply because inspection succeeded. Use `Route::IsolatedChild`
only when the host guarantees a fresh instance without forwarding or shared
services. Delegated and reused routes carry no SDK additions.

`SessionPlan::spawn` consumes the plan. Selected IDs and a correlation ID
travel in the child environment as JSON under `OPENSCP_DAWN_SESSION_V1`
with fields `capabilities` and `session`. A cooperating adapter must consume
this value before passing an environment to descendants. A pre-existing value
is preserved and blocks new selections. The ID is not an authorization token.
Validate receipts against an independent live process observation with
`LaunchedSession::matches`. A selection or matching identity alone provides
no evidence of actual performance gains.

## Cooperative adapters and launch status

For an explicitly selected Windows executable use `LaunchPlan::selected` with
the real path and Box ID. Keep `direct` for the standard entry. A bundle or
client URI is dispatched by the host. Derive the route with `LaunchContext`,
then call `negotiate`. `SessionPlan::prepare` returns a downgraded plan with
the original diagnostic on failure. Spawn once and poll `LaunchedSession::state`.
An early exit may be a handoff. Verify the actual game independently before
displaying an active session.

Cooperating code can parse `SESSION_KEY` with `RuntimeAdapter::from_request`
and an independent local allowlist. Its `evaluate` callback returns a hit,
a cache miss, or an error. Only pure candidates may run before the original
operation. Signal `disconnect` on loss of the host channel or lease expiry.
Send `receipt` via a trusted channel and check `verified_usage` on the host.
The host owns transport, timeouts and any subsequent-session quarantine.

## Learning package reads

Record successful stored-byte reads with `LoadTrace::record` in first-use
order. Stop recording when it returns false. Keep completed traces in host
storage with `encode` and `decode`. The host must scope the revision to a
single package, game build, content order and city revision. No paths are
supplied by the trace. Collect at most 16 runs of 4096 reads each.

`LoadTrace::plan` ranks identical ranges by number of distinct loads, then
by earlier consumption. It charges overlapping bytes once and returns a
`ReadAhead` plan. Use a separately opened file and recheck the current
revision before each run. On a stale trace or an I/O error, skip warmup.
The normal load should never wait for a warmup worker.

## Cooperative runtime boundary (SCP-24)

At initialization, call `CooperativeRuntime::bind` with the isolated session request,
local trusted offers, independently verified target facts and a monotonic deadline.
A missing session, late initialization or inactive capability keeps the ordinary
path. Rebuild facts after every process restart. Never construct an authorized
profile by copying an untrusted launch request.

Use `call` only for deterministic reads. Include ordered content digests, settings,
region/city revision and all operation arguments in the key. The first call runs
the original. A validated hit returns the cached output. A key change or rejected
value runs the original once and refreshes the entry. Validator errors or Rust
unwinds disable that capability and its dependents. Do not cache event dispatch,
simulation mutations or callback effects. Do not rely on unwinding across FFI.

Call `disconnect` at the first safe boundary after losing the host. Expiration is
observed at the next call, active check or report. Send `RuntimeReport` over the
host's trusted channel. While the process is alive, use `verified_runtime` with
a separate process observation. Inspect the per-capability counters and faults.
A selected offer with zero hits supplies no evidence of use or speedup.

The two cooperative test executables exercise different compiled implementations
and interface versions. Their live process receipts are offline SDK evidence.
Use these contracts only in the consuming application or its own standalone workers.
Do not instrument SimCity. Worker activity cannot establish game readiness or performance.

## EA service preflight on Windows

Both SDK spawn paths call `ea::prepare` immediately before dispatch. This applies
to SimCity.exe with SHA-256
`4e5f136a7bf58a52c4b97ed9c9a615a118d4a696e13aa8caa6a0a51fd4516d35`.
For custom launchers that call ShellExecute or construct a raw Command, keep
the guard alive through dispatch on the launch worker. Plan previews stay pure.

```rust
fn dispatch<T>(exe: &std::path::Path, send: impl FnOnce() -> std::io::Result<T>)
    -> std::io::Result<T> {
    let _guard = sc_launch::ea::prepare(exe)?;
    send()
}
```

Preflight checks the local EA service, starts it if stopped, and can restart it
once after a matching helper timeout or sustained desktop disconnect. A recovered
service with a running client needs a new IPC connection record. An absent
desktop client can still start through EA's normal handoff. A missing history
alone cannot trigger a restart. A busy launcher, denied service access or
reconnection timeout returns an error. Surface the error and skip dispatch.
The worker polls for up to 30 seconds. Starting or restarting a shared service
can affect other EA activity. No network settings change. No launch is retried.
The default also checks for two earlier service processes with timeouts for
this installation and a completed 3.0–3.6 second handoff on the current
process. It requires a connected desktop, an idle launch path and existing
service restart rights. A fresh service skips this precaution. An explicit
`ea::prepare_with_policy(exe, false)` keeps only the reactive checks.
A successful preflight cannot predict how quickly a future helper will connect.

On Windows, a launcher that tracks unconfirmed starts can call
`ea::Watch::after_dispatch(exe)` immediately after dispatch. Keep this cursor
only for that request. Poll it on a background executor every two seconds
until the game is confirmed, the request changes or the result is terminal.
The cursor examines only new service records for the same process and game.
After a logged timeout and helper disconnection, two quiet observations at
least two seconds apart permit one recovery attempt. The observation window
is 90 seconds, followed by up to 30 seconds for service recovery. A rotated
or unavailable log can leave the result unknown. Continue ordinary process
detection on `Finished`. On `Reconnected` or `Unconfirmed`, end the pending
request, show the outcome and leave the next launch to the user.
