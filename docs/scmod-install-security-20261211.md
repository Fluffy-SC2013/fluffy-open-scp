# SCMOD installation security model (SDK 0.3.8)

## Scope and trust

Every SCMOD, including every transitive dependency, is untrusted input. The
installer is a data-only deployment engine. Installing a Mod grants bounded
file deployment, not permission to execute its commands, invoke the extension
host, download dependencies from manifest URLs, or modify arbitrary paths.
The existing import/install workflow and SCMOD v1 format remain unchanged.
Default checks apply to both the legacy archive entry and the managed entry.

The host selects an instance, save root, explicit save-update identity and local
archive catalog. These selections and the installed SDK binary are trusted.
SCMOD cannot expand those selections. A SHA-256 digest establishes exact content
identity, not the publisher's identity or benign behavior. There is currently no
publisher PKI, signed-registry protocol, revocation service, or malware verdict.
Selecting a local archive remains a trust decision; cached metadata is not proof.
This follows the distinction between integrity and authenticity in
[OWASP's supply-chain guidance](https://cheatsheetseries.owasp.org/cheatsheets/Software_Supply_Chain_Security_Cheat_Sheet.html).

## Enforced installation policy

| Threat | Enforcement | Regression evidence |
| --- | --- | --- |
| Archive traversal, duplicate/case-colliding names, ADS/device names | Existing portable path/canonical manifest rules; exact declared file set; strict ZIP headers | Codec adversarial archive suite |
| ZIP symlink/device members | Reject non-regular Unix member types during archive preflight | `scmod/tests/link_entries.rs` |
| ZIP/resource exhaustion | Existing archive/file/ratio/total budgets; managed graph adds aggregate byte/file limits, package/candidate/solver limits | Codec budget tests and managed graph budget test |
| Predictable staging file or link overwrite | Fresh private staging child; validate all existing ancestor links/reparse points; keep prepared staging private to the plan | Staging hardlink and Unix symlink tests |
| Executable/script dropped through save metadata | Deny active suffixes, shortcut/autorun/workspace activation names; reject PE/ELF/Mach-O/shebang headers even under another name | Save payload security cases |
| Arbitrary native binary deployment | GameData members remain named `.package` resources; native DLL and EXE paths/bytes use the existing pinned SDK contracts | Existing native runtime gates; actual-map readback |
| Installer hooks, shell commands, manifest downloads | No SCMOD executor, lifecycle hooks or URL fetcher exists; unknown extension metadata is inert | Security report declares `install_hooks=false`, `downloads=false`; deployment uses fixed Rust paths |
| Dependency content substitution | Verify entire archive, lock exact versions and hashes, reverify before writes; installed receipts and dependency bytes are checked | Frozen/changed archive and installed-byte tests |
| Same identity/version from different archive content | Reject ambiguous catalog assignments unless the host explicitly selects a content hash with `Catalog::pin`, or supplies an exact frozen lock | Managed identity ambiguity test |
| Impersonated SDK capability | Reject root/dependency Mod identities reserved for SDK capabilities; package declarations cannot install an arbitrary capability implementation | Reserved identity test |
| Forged receipts or destination escape | Bound receipt size, check schema/identity/version/hash, restrict native destinations, reject relative/parent traversal and linked ancestors | Receipt path forgery test |
| Mutable public plan views | Seal manifest, archive hash and deployed file list during preparation; reject later changes before ledger/file writes | Plan mutation test |
| Partial graph installation or inventory failure | Existing native/save/capability checks plus nested whole-graph rollback and atomic lock publication | Managed joint upgrade and inventory-failure tests |

The path and compression rules address the classes described by
[CWE-22](https://cwe.mitre.org/data/definitions/22.html) and
[CWE-409](https://cwe.mitre.org/data/definitions/409.html).

`ArchivePlan::security()` provides a machine-readable report with the policy
version and archive hash. Its `game_content_sandboxed` field is explicitly false.
Hosts should translate stable `security_*` errors and show the affected phase;
they must not relabel archive verification as a malware scan. Security failures
have no “install anyway” path in the package manager.

## Preserved behavior and limits

Native `.package` files may contain scripts consumed later by the game. Wrapping
them in SCMOD does not sandbox their runtime behavior or fix vulnerabilities in
the game, WebKit, codecs or drivers. Static filename/header screening is a
deployment restriction, not proof that arbitrary data is safe. Authored package
scripts and the existing shared-panel recipe remain supported; the installer
never executes those scripts. Existing pinned runtime validation, six-slot
materials/rendering contracts, map UI merge, save identity/fingerprint checks,
and process-scoped write protection are not bypassed by managed admission.

The policy does not defend against an administrator or a same-user process
actively racing filesystem operations or rewriting the trusted SDK/host. A
handle-relative OS sandbox and crash-recovery journal are not implemented.
The instance guard prevents competing managed operations; a crash can leave a
guard requiring recovery. Host database commits must still be atomic. Existing
unmanaged native packages are not authenticated or retroactively quarantined.

Future signed catalogs can bind publisher keys and approved hashes before
`Catalog::add`/`pin`, without changing authoring or adding install scripts.
No signature support is claimed in this release. A future downloader must use
an explicit trusted registry policy and pinned hashes; SCMOD-supplied arbitrary
URLs must never become an implicit dependency source.
