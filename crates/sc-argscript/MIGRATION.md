# ArgScript Rust migration status — 2026-12-08

Status: **partial implementation; complete migration and native compilation acceptance pending**.
The initial extraction design remains in DESIGN.md as a historical baseline.

## Implemented unified API

Parser::parse/analyze/compile/evaluate and Config are re-exported at crate root.
Existing SDK consumers keep `openscp_sdk::argscript`; default SDK features do not change.
The library never invokes Python, C++, a game process or package deployment.

Implemented from the pinned models and public C++:

- Raw decimal/base-N integer reading, 64-bit clamp and low-word conversion; raw
  decimal real reads including incomplete exponent and wrapped exponent counter.
- Integer/unsigned/boolean/real recursion, eager boolean RHS, right-associative
  exponent/relations, explicit float stores, vectors/RGBA and registered functions.
- Expression dialect selection; callback keys remain exact-case. match/eq,
  varExists/defExists/commandExists and explicit version functions are installed
  in the source host. Unresolved native numeric branches remain errors.
- Argument specifications, optional dependency slots, ordered options, enums,
  arrays/repetition, flags, conversion failures/partial writes and checked dispatch.
  ParseRGB remains a deferred native route; known C++ RGB behavior is not silently
  substituted for the unrecovered game entry point.
- Macro/namespace/include infrastructure, typed setters and arrays, enum setters,
  undefine/sundefine, purge, directory stack, eval, explicit output/wait/help effects,
  script versions and screate with retained raw suppressed diagnostics.
- Lossless lexical document and discontinuous original byte spans. The prior
  bool/match-only evaluator delegates to the shared numeric implementation now.
- Typed H&V domain instructions: resources, dynamic bin reads, application counts,
  schedule, control flags, transport, branches/createUnit, agent tests and events.
- Strict compile gate plus experimental retail 5/2/14 resource-rule writer.

## Real-game evidence

Source package, read-only:
`D:/ea-games/simcity_offline/SimCity：Cites of Tomorrow/SimCityUserData/EcoGame/HeroesAndVillains-Scripts_257365692.package`

SHA-256: `2e754389d59790bba6fbc56c74b069fe13db8e02e9df5ccb6459c9426219791a`.
All 23 extracted AEC payload hashes were compared to the original package's unique
full-TGI entries before parsing. No later patch binary was used as a source oracle.

Roots 8F06F716 and F6ED959D:

| Check | Result |
|---|---|
| Strict preprocessing | Failed: missing external time definitions |
| Explicit symbolic analysis | 2287 command rows; all ordered argument values and definition file/physical line match Python |
| Typed domain IR | 334 rules: 331 unitRule + 3 globalRule |
| Native resource-rule subset | 36 separate experimental ERZ files |
| Independent readback | exact container consumption + 416 source/decoded-field checks passed |
| Native encoding rejection | 274 unsupported instructions; 21 unrecovered implicit-application policies; 3 globalRule |
| Complete corpus compilation | **Failed / acceptance pending** |
| Original package byte equality | Not claimed |
| In-game operation | Not run; not claimed |

Eight unresolved externals remain: ThirtyGameMinutes, GameHour, GameDay,
SixGameHours, Hour8, Hour19, Hour7, TenGameMinutes. Analysis preserves their names
only. Neither semantic lowering nor native encoding invents their values.

Reproduce from SDK branch, setting CARGO_TARGET_DIR to a project tmp child if desired:

```powershell
python -B scripts/check_argscript_corpus.py --sources D:/rust/packages/fluffy-open-scp/tmp/aec-extract --source-package 'D:/ea-games/simcity_offline/SimCity：Cites of Tomorrow/SimCityUserData/EcoGame/HeroesAndVillains-Scripts_257365692.package' --out D:/rust/packages/fluffy-open-scp/tmp/argscript-sdk-20261208/corpus
```

The checker deliberately exits 1 for the failed full gate. Detailed raw failures,
source identities, per-rule rejections and native output hashes live in that output
directory (rust-corpus.json, rust-expanded.json, validation.json). The Rust library
is used directly; Python is only the independent test oracle.

## Remaining scope / blockers

This is not all Python/C++ functionality unified yet. Outstanding work includes:

1. General host-registered block/meta-command lifecycle, command queues and full
   file hotload/help rendering adapters. The source callback is not advertised as
   a complete replacement for cParser's arbitrary host registration interfaces.
2. Complete ConstructSpec declaration compiler; the Rust API currently consumes
   explicit typed ArgInfo/OptionSpec definitions. The caller-owned conversion registry
   has now been implemented (see the follow-up below).
3. Original source-column maps across variable/macro substitutions, external-variable
   provider callbacks and all native include-root/path rules. Lexical source mapping
   and file/line/include/macro chains are available separately.
4. Source compiler policies absent from the recovered runtime implementation:
   implicit maxApply, all control/event/transport encodings, global/map/zone rule
   encoding, native registration catalogs and the eight real external definitions.
   Runtime constructors/readers alone are insufficient evidence for those policies.
5. Exact x87/EA printf behavior, extreme numeric cases and target-runtime acceptance.

No application, SQLite, existing game resources, saves or deployment set changed.
Full acceptance must remain pending until the missing contracts are recovered and
all real roots pass strict native compilation and independent readback.

## Local regression results

40 Rust tests plus 1 doctest pass, including 453 pinned numeric differential cases.
The unchanged Python reference suite passes 164 tests. SDK standalone ArgScript,
default features with ArgScript and the SDK native-write/readback regression pass.
New-package clippy and SDK clippy with dependency linting excluded pass; fmt and
rustdoc with warnings denied pass. A broader SDK clippy invocation is blocked by
an existing unused dbpf::erz::fnv1_name_hash warning; that frozen unrelated code
was not changed. These regression passes do not override the failed full-corpus
compile gate above.

## Follow-up: explicit host conversions

ConversionRegistry and Parser::convert now expose the Python model's caller-provided
route map without invoking Python. Routes are exact-case and support replacement,
removal and isolated configuration. Typed callback results are checked against the
requested scalar type or vector shape. Raw failure, route, argument index, flags
and prior writes are retained. Checked consumers never run on failed or deferred
conversion. A caller can explicitly supply ParseRGB; the default game route remains
deferred and this does not claim recovered native RGB semantics.

Seven focused regressions cover routing, type/shape rejection, arrays, failure
state, exact-case registration and checked dispatch. Total sc-argscript regressions:
47 tests plus 1 doctest. The original real-corpus acceptance status above is unchanged.
