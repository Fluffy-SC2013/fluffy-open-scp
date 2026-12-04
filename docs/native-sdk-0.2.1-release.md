# SDK 0.2.1 — Windows process scan cold-start fix

The 0.2.0 post-release Actions run failed on Windows because the first CIM
process enumeration exceeded the hardcoded five-second helper deadline. Ubuntu
passed. Original failure: https://github.com/Fluffy-SC2013/fluffy-open-scp/actions/runs/47353763503

The runtime now uses a 30-second default deadline and exposes
ProcessScanner::with_timeout for explicit positive deadlines up to 60 seconds.
Timeout still kills/reaps the helper and returns an error, never NotRunning.
Polling should run off the UI thread with no overlapping scans; failed polls
remain unverified time in PlayTimeTracker. Tests exercise forced native timeout,
helper cleanup, configurable limits and the production default. Windows CI now
also executes native i686 scanning and the extended i686 SDK consumer.

Source d4939b4f13b7797ccf1a996c42b8403e51c73c3e passed both Windows and Ubuntu
Actions before publication: https://github.com/Fluffy-SC2013/fluffy-open-scp/actions/runs/47356406322
The local full feature matrix, strict Clippy and x64/i686 scanner suites passed.
Published sc-launch 0.1.2 and openscp-sdk 0.2.1 use that clean source revision.
Registry-only consumers passed five tests each on x64/i686, including the public
timeout configuration plus population, six resource outputs, clock, accounting
and the preserved installer entry. Upload, registry and consumer checksums match.
Receipt: releases/native-sdk-0.2.1.json.

Population/resources/save/installer implementations are unchanged from 0.2.0.
No test was skipped, no game was launched, no live package or save was modified.
Real SimCity lifecycle acceptance remains user-owned; backend process tests use
their own test process. The old 0.2.0 failure record is retained rather than hidden.
