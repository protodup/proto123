# Implementation Plan: Workbook Files, Multiple Sheets, and Remote Loading

**Branch**: `002-ods-csv-multisheet-io` | **Date**: 2026-11-26 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `.specify/specs/002-ods-csv-multisheet-io/spec.md`

## Summary

Turn the Spec 001 single in-memory sheet into a document editor: an ordered workbook of up to 256 worksheets with a keyboard- and mouse-operable tab bar; formulas with cross-sheet references, ranges across sheets, string literals, `&`, comparisons, and postfix `%`; a pure-Rust ODF 1.3 `.ods` reader and writer; `.xlsx` and CSV/TSV import; local open and save, URL loading, and an opt-in server push on both targets; and `cargo xtask ods-conformance` over a clean-room fixture corpus.

**Scope change made during planning** (research R1): CSV/TSV **export** conflicts with constitution Principle IV ("output is always ODS") and AGENTS.md rule 16. The operator chose to drop it. The spec was updated (Clarifications; FR-018 and FR-033 withdrawn; User Story 5 is import-only; SC-011 rewritten; `File → Export` removed).

Technical approach (see [research.md](research.md)):
- A new L3 crate, `proto123-package`, owns a small ZIP reader and writer (`miniz_oxide`, `crc32fast`) and a guarded `quick-xml` reader. It is shared by `proto123-ods` and `proto123-xlsx`. The `zip` crate is rejected because it pulls `wasm-bindgen` into L3 on wasm32.
- Formulas refer to sheets by name. Rename rewrites them in one undo step. The dependency graph keys on `(SheetId, CellAddr)` and tracks sheet names, so references to missing sheets give `#REF!` and recover when the sheet appears.
- I/O is an effect protocol: commands queue intents, the host drains `take_effects(now)` (bytes are built there with the host clock), and results return as `io.*` commands. Web host: `fetch`, picker, download, `onSaveOds`, `beforeunload`. Native host: `std::fs` with an atomic rename, `ureq` with rustls, ring, and the OS verifier on a worker thread.
- All policy (format detection, URL resolution and same-origin, naming, limits, messages) stays in the core.

## Technical Context

**Language/Version**: Rust 1.99.1, edition 2024 (unchanged, `rust-toolchain.toml`).

**Primary Dependencies** (new; all licences checked in research R2, R4–R6):
- `proto123-value` (L0): `chrono` 0.4.45, `default-features = false, features = ["alloc"]`.
- `proto123-package` (L3): `miniz_oxide` 0.9, `crc32fast` 1.5 (`default-features = false`), `quick-xml` 0.42 (`default-features = false`).
- `proto123-ods`, `proto123-xlsx`, `proto123-csv` (L3): workspace crates only (+ `quick-xml` via `proto123-package` re-exports).
- `apps/proto123-term` (L6, native only): `ureq` 3.5 (`default-features = false, features = ["rustls-no-provider", "platform-verifier"]`), `rustls` 0.23 (`default-features = false, features = ["ring", "std", "tls12"]`).
- `apps/proto123-wasm`: no new crates (I/O happens in `host.js`).
- `xtask`: `proto123-testkit`, `proto123-ods`, `proto123-xlsx`, `proto123-csv`, `proto123-calc` (workspace crates).

**Storage**: Files only: `.ods` read and write; `.xlsx`, `.csv`, `.tsv` read. No database, no browser storage.

**Testing**: `cargo test` (one `tests/it/main.rs` per crate), the shared scenario suite in `proto123-testkit` with `FakeHost` for both `HostKind`s, `cargo xtask ods-conformance` (corpus round-trip, writer rules, hostile sweep), the ignored `panic_hunt` sweep extended with the hostile corpus and mutations, ignored performance tests (`io_perf`, `frame_budget`), and `cargo clippy -D warnings`.

**Target Platform**: Unchanged: `wasm32-unknown-unknown` in evergreen browsers; native Linux (including the virtual console), macOS, and Windows terminals. The native build now needs a C compiler (`ring`).

**Project Type**: Cargo workspace: layered libraries, two front-end apps, and `xtask`.

**Performance Goals**: Open plus recalculate 3 sheets / 100,000 cells (25% formulas) in < 2 s, and save in < 2 s, on both targets (SC-004). Sheet switch and a cross-sheet-dependent edit in ≤ 16 ms with 3 × 10,000 cells (SC-008). A 10-cell far-corner sheet saves to < 20 KB (SC-005). Every hostile fixture is rejected in < 2 s (SC-003).

**Constraints**: Codecs are bytes-in/bytes-out (FR-043); no clock in the core (FR-027); byte-identical output for the same save time on both targets (FR-028); the FR-030 read limits; no panics (AGENTS rule 13); no secrets in status, live region, or logs (FR-040); one `<canvas>`, one live region, one hidden file input; WebAssembly growth ≤ +150 KiB gzip (R22).

**Scale/Scope**: ≤ 256 sheets, ≤ 1,000,000 populated cells per workbook; about 20 new command ids (contracts/commands.md); 3 new L3 codecs plus `proto123-package`; about 45 corpus fixtures. Baseline WebAssembly size (indicative, R22): 357,050 B raw, 166,171 B gzip.

No open "NEEDS CLARIFICATION" items remain. All are resolved in research.md.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-checked after Phase 1 design (below).*

| # | Gate (constitution v1.2.0) | Status | Evidence |
|---|---|---|---|
| 1 | Web free of per-cell DOM (I) | ✅ PASS | Tab bar and every prompt are drawn by `proto123-tui` on the single canvas. `index.html` adds one hidden `<input type=file>` with no cell content ([wasm-bridge](contracts/wasm-bridge.md) §1). |
| 2 | Keyboard **and** mouse for every interaction (III) | ✅ PASS | Every new command has a key or `/` path and a mouse path ([commands](contracts/commands.md)): tabs click, double-click, hover, markers, `[+]`; `Ctrl+PgUp/PgDn`, `Ctrl+O`, `Ctrl+S` all also in `/` menus; prompts use the Spec 001 `DIALOG` text field and buttons. |
| 3 | Logic in the shared core (II) | ✅ PASS | Detection, URL policy, naming, limits, and messages are in `proto123-engine`. Codecs are pure L3. `host.js` and `proto123-term` only run effects ([host-io](contracts/host-io.md) §2, §5). The one host duty that is not I/O, the `beforeunload` toggle (FR-061), is recorded in Complexity Tracking. |
| 4 | Both targets; differences documented (II) | ✅ PASS | One protocol, with `HostKind` selecting exactly the FR-051 differences (R8). The shared scenarios run for both targets (FR-050, SC-012). |
| 5 | ODF compliance (IV) | ✅ PASS (after R1) | The writer follows [ods-mapping](contracts/ods-mapping.md) §1–§2; types, multiple sheets, and `of:=` formulas round-trip; checked by `ods-conformance`. `.xlsx` and CSV/TSV are read only. CSV export, which violated "output is always ODS", was **removed from the spec** by operator decision. |
| 6 | 16 ms budget and wasm size measured (I) | ✅ PASS | Loads and pushes are asynchronous with a status (FR-039); switching is O(1) view swap; SC-008 measured with `frame_budget`. Size: baseline recorded, +150 KiB gzip ceiling, reported by `cargo xtask wasm` (R22). |
| 7 | Minimal-terminal profile (V) | ✅ PASS | Tab markers and the ellipsis come from theme glyph sets (ASCII `<` `>` `~`); the active tab uses inverted video plus brackets; every modified key has a `/` path; native file and HTTP I/O need no graphical session. |

Additional AGENTS.md rules checked: rule 10/27 licences (all approved; the CDLA `webpki-roots` is avoided, and `webpki-root-certs` is reachable only on wasm32, which `proto123-term` never builds — R6); rule 12 (`chrono` for every calendar step, R5, R14); rule 13 (no `unsafe`, no panics; the hostile corpus and `panic_hunt` cover the codecs); rule 14 (I/O results are registered commands, R7); rule 15 (left-out content, protected formulas, and untranslatable formulas are reported, never silent; R19); rule 16 (output is `.ods` only, R1); rule 17 (catalog keys, contracts/commands.md); rule 23/FR-060 (formats named factually); rule 24/25 (clean-room fixtures from text sources, provenance in `ATTRIBUTION.md`, R21); rule 30 (hostile inputs in the corpus and sweep); rule 31 (one `tests/it` per crate).

**Result: PASS** after the R1 scope change. No unjustified violations. The deviations are recorded in Complexity Tracking.

### Post-design re-check (after Phase 1)

Re-checked against [data-model.md](data-model.md) and [contracts/](contracts/): no browser, terminal, file-system, or clock type appears below L6. `take_effects(now)` keeps the clock in the hosts. The codecs depend only on L0–L2 and `proto123-package`. The `.ods` writer contract enforces every Principle IV package rule and is checked automatically. The web host's complete duty list ([wasm-bridge](contracts/wasm-bridge.md) §3) has no rules in it. **PASS.**

## Project Structure

### Documentation (this feature)

```text
.specify/specs/002-ods-csv-multisheet-io/
├── plan.md              # This file
├── research.md          # Phase 0: decisions R1–R26
├── data-model.md        # Phase 1: entities, invariants, state machines
├── quickstart.md        # Phase 1: runnable validation guide
├── contracts/
│   ├── commands.md          # new and changed CommandIds, menu tree, bindings, string keys
│   ├── host-io.md           # effect/result protocol shared by both hosts and FakeHost
│   ├── wasm-bridge.md       # JS exports, Reply/WebEffect, PROTO123_CONFIG, host.js duties
│   ├── native-cli.md        # positional file/URL, push options, loop, atomic save, quit
│   ├── formula-grammar.md   # grammar additions, sheet refs, .xlsx flavour, OpenFormula mapping
│   ├── ods-mapping.md       # package layout, cell mapping, read rules, left-out triggers
│   ├── xlsx-import.md       # parts, cells, formats, formulas, shared formulas
│   ├── csv-import.md        # RFC 4180 rules, classification order, limits
│   └── corpus-and-xtask.md  # corpus layout, .expect format, xtask corpus / ods-conformance
├── checklists/requirements.md
└── tasks.md             # Phase 2 (/speckit-tasks — not created here)
```

### Source Code (repository root)

```text
crates/
├── proto123-value/      L0  + TypedNumber/NumKind/CurrencyCode, MAX_TEXT, chrono date/time helpers, parse_plain_number (moved from engine)
├── proto123-formula/    L1  + SheetRef/SheetSpan, Text/Concat/compare/Percent, Flavour, openformula.rs, rename_sheet, sheet-aware eval
├── proto123-model/      L1  + Worksheet, ColumnRuns, DocMeta, multi-sheet Workbook, check_new_name, CellContent::{Bool,Typed,Protected}
├── proto123-calc/       L2  CalcSheet→CalcBook (rename-only commit first); CellKey graph, name_dependents, from_workbook
├── proto123-ops/        L2  Step (cells + SheetChange) replaces CellDelta; multi-sheet Move rewrites
├── proto123-package/    L3  NEW: zip read/write, Budget, ReadLimits, GuardedReader (quick-xml)
├── proto123-ods/        L3  NEW: read_ods, write_ods
├── proto123-xlsx/       L3  NEW: read_xlsx (import only)
├── proto123-csv/        L3  NEW: read_csv (import only)
├── proto123-engine/     L4  + document.rs, files.rs (detect/decode/encode), io.rs (Intent/Effect/Pending), url.rs, sheets.rs, file_cmds.rs; prompts generalized; Status args; strings
├── proto123-tui/        L5  + tab bar widget + tab_window(), HitTarget::{SheetTab,AddSheet,TabMarker}, InputMapper bindings, hover
└── proto123-testkit/    support  + FakeHost, scenarios s002/us1–us5 and us8 (Spec 002), odf validator, zipbuild, .expect parser
apps/
├── proto123-wasm/       L6  Reply/WebEffect, io_* exports, start() config
└── proto123-term/       L6  args (FILE|URL, --push-*), fs adapter (atomic save), http worker (ureq), poll loop, app.quit
web/{index.html,host.js}     hidden picker input; effect runner; consumed-key preventDefault; beforeunload
xtask/src/{layers.rs,corpus.rs,conformance.rs,main.rs}   proto123-package registered; Tooling→Support edge; new subcommands
corpus/{src,valid,hostile,README.md}                     clean-room fixtures (contracts/corpus-and-xtask.md)
docs/                        interaction-spec §1/§3/§4.3/§5, feature-names §4, parity-checklist, odf-conformance §3/§5/§7/§8, web-integration §2, architecture "Current state", development (C compiler)
ATTRIBUTION.md               fixture table (FR-048)
AGENTS.md                    "This repository" layout: add proto123-package (L3)
```

**Structure Decision**: The Spec 001 L0–L6 workspace, plus the L3 crates `AGENTS.md` already plans (`proto123-ods`, `proto123-xlsx`, `proto123-csv`) and one new L3 crate, `proto123-package` (R3). Same-layer edges stay allowed when acyclic (`proto123-ods → proto123-package`). One change to the layer rule: `proto123-testkit` (Support) may be a normal dependency of `xtask` (Tooling) only (R21).

## Implementation phases (input to /speckit-tasks)

1. **Baseline and moves** (no behavior change): record the `cargo xtask wasm` baseline on `main`; rename `CalcSheet` → `CalcBook`; move `parse_plain_number` to `proto123-value`. Each is its own commit (AGENTS rule 8).
2. **Values and formulas** (FR-052–FR-054, FR-063, FR-034): `TypedNumber` plus display; text limit; lexer/parser/printer additions; `Flavour`; evaluator for `&`, comparisons, `%`, Text/Bool results; `openformula.rs` with the round-trip property test.
3. **Multi-sheet core** (FR-001–FR-005, FR-010–FR-013, FR-062): `Worksheet`/`Workbook`; sheet refs in AST and eval; `CellKey` graph with `name_dependents`; `CalcBook::from_workbook`; `Step` undo with add and rename; multi-sheet Move.
4. **Engine sheets and tabs** (US2; FR-006–FR-009, FR-016, FR-045): per-sheet views; `sheet.*` commands; rename prompt and validation; tab bar layout, markers, hover, and hit targets; console-profile frame tests.
5. **Package and codecs** (US1, US5, US6, US8; FR-023–FR-032, FR-055–FR-058): `proto123-package` with the hostile tests first; `write_ods` then `read_ods`; `read_csv`; `read_xlsx`; left-out detection.
6. **Engine files and I/O** (US1, US3, US4; FR-014–FR-022, FR-035–FR-040, FR-059, FR-061): `Document`, unsaved flag, `files::{detect, decode, encode}`, `url.rs`, intents and effects, `take_effects`, generalized prompts, `Status` args, every `file.*`/`io.*`/`app.quit` command, and strings. The `FakeHost` scenarios cover every failure path in SC-009.
7. **Hosts** (FR-041, FR-042, FR-051): `proto123-wasm` `Reply`/`WebEffect`/`io_*`; `host.js` effect runner; `index.html` picker; `proto123-term` args, fs adapter, HTTP worker, poll loop, quit. The shared scenarios run through both translations.
8. **Conformance and corpus** (US7; FR-046–FR-049): `proto123-testkit::{odf, zipbuild}`; `corpus/src` fixtures; `xtask corpus` and `ods-conformance`; `ATTRIBUTION.md` rows; `panic_hunt` sweep; `xtask ci` gains both commands. Adding them to `.github/workflows/` is a separate infrastructure PR (AGENTS rule 18).
9. **Docs and measurement**: the docs listed above; `cargo xtask wasm` after-size; native binary size; `io_perf` and `frame_budget` results in the PR description.

## Complexity Tracking

| Item | Why Needed | Simpler Alternative Rejected Because |
|---|---|---|
| New L3 crate `proto123-package`, not in the AGENTS.md layout list | `.ods` and `.xlsx` readers need the same ZIP budget, XML depth, and DTD guards (FR-030, FR-057) | A module inside `proto123-ods` would force `proto123-xlsx → proto123-ods`, which hides ownership; copies in both codecs would drift. The AGENTS.md "This repository" list is updated in the same PR for operator review (R3). |
| In-house ZIP reader and writer (≈400 lines) instead of the `zip` crate | `zip` 9.8 pulls `getrandom` → `wasm-bindgen` into L3 on wasm32 even with default features off, which breaks `xtask layers` and needs a JS backend | The `zip` crate (above). The constitution explicitly allows a custom container on `quick-xml`. Risk is covered by the hostile corpus, mutation sweep, and CRC and bounds checks (R2). |
| Native TLS stack (`ureq` + `rustls` + `ring`): about +1.5–2.5 MB native binary and a C compiler at build time | Principle V requires native remote loading and `PUT`/`POST` push over `https` | `reqwest` (needs `tokio`); a `curl` subprocess (platform-dependent, untyped errors); no TLS (most URLs are `https`); `aws-lc-rs` (needs CMake and NASM). The size is measured and reported (R6). |
| `xtask` normal-depends on `proto123-testkit` (layer rule relaxed for Tooling only) | AGENTS.md puts the ODF structural validators in testkit; `ods-conformance` runs them in process | Duplicating the validator in `xtask`, or shelling out to a test binary and parsing its output. Shipped crates still cannot depend on testkit normally, and `xtask layers` tests both edges (R21). |
| `host.js` toggles a `beforeunload` handler when the core emits `UnsavedChanged` (FR-061) | Closing or reloading the tab must not lose unsaved work silently, and the canvas cannot draw a dialog during unload | Drawing our own dialog (impossible during unload) and no prompt (silent data loss). The handler runs only on an engine request, holds no rule or text (the browser draws its own prompt), and is treated as browser-level I/O requested by the Rust engine (constitution Principle II item 3) |
| The typed label prefix `'` on plain left-aligned text is not persisted in `.ods` | ODF has no standard place for it, and Spec 001 FR-005 keeps typed prefixes | A private-namespace attribute would be dropped by other suites; dropping typed prefixes would change shipped Spec 001 behavior. Round-trip equality compares text and alignment (R16). |
