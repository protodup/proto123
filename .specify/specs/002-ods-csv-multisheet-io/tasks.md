---

description: "Task list for Spec 002 — Workbook Files, Multiple Sheets, and Remote Loading"
---

# Tasks: Workbook Files, Multiple Sheets, and Remote Loading

**Input**: Design documents from `.specify/specs/002-ods-csv-multisheet-io/`

**Prerequisites**: [plan.md](plan.md), [spec.md](spec.md), [research.md](research.md), [data-model.md](data-model.md), [contracts/](contracts/), [quickstart.md](quickstart.md)

**Tests**: Requested. The spec requires a shared scenario suite on both targets (FR-050, SC-012), exact-value formula checks (SC-014, quickstart §2), every failure path leaving state unchanged (SC-009), a hostile corpus with zero aborts (SC-003), and `cargo xtask ods-conformance` (FR-046). Test tasks come before the implementation they guard inside each phase. Per AGENTS rule 31, each crate keeps one integration binary `tests/it/main.rs` with one module file per area (`tests/it/<area>.rs`, registered in `main.rs`). The only extra binaries are the existing `crates/proto123-engine/tests/panic_hunt.rs` and `crates/proto123-tui/examples/frame_budget.rs`.

**Organization**: Tasks are grouped by user story. Phases 1–2 hold the moves, the value and formula extensions, and the multi-sheet core that every story needs. Story phases follow priority order: US1, US2, US3 (P1), US4, US5, US6, US8 (P2), US7 (P3).

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependency on an incomplete task)
- **[Story]**: User story the task belongs to (US1–US8)
- Field constraints are cited as `data-model.md` `Entity.field`. The constraint text lives there and is not repeated here.

## Path Conventions

Cargo workspace at the repository root: libraries in `crates/<name>/src/`, apps in `apps/<name>/src/`, web host in `web/`, tooling in `xtask/src/`, fixtures in `corpus/`. Every new crate is `src/lib.rs` + `tests/it/main.rs` with `[lints] workspace = true`. New Spec 002 shared scenarios live in `crates/proto123-testkit/src/scenarios/s002/` so they do not collide with the Spec 001 `us1.rs`–`us5.rs`.

## Commit rule

AGENTS rule 8: T007 (rename) and T008 (move) are each their own move-only commit, made before any behavior change in the same crates.

---

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: Baseline measurements, new crate skeletons, dependency pins, and the layer rule change.

- [X] T001 Measure the baseline on `main` before any change: run `cargo xtask wasm` and record raw and gzip bytes, and `cargo build --release -p proto123-term` and record the binary size; replace the indicative numbers in `.specify/specs/002-ods-csv-multisheet-io/research.md` R22 with the measured ones (SC-010)
- [X] T002 Add workspace members `crates/proto123-package`, `crates/proto123-ods`, `crates/proto123-xlsx`, `crates/proto123-csv` to the root `Cargo.toml`, each with `Cargo.toml` (`[lints] workspace = true`), an empty `src/lib.rs`, and `tests/it/main.rs`; add `[workspace.dependencies]` pins `chrono = { version = "0.4.45", default-features = false, features = ["alloc"] }`, `miniz_oxide = "0.9"`, `crc32fast = { version = "1.5", default-features = false }`, `quick-xml = { version = "0.42", default-features = false }`, `ureq = { version = "3.5", default-features = false, features = ["rustls-no-provider", "platform-verifier"] }`, `rustls = { version = "0.23", default-features = false, features = ["ring", "std", "tls12"] }` (research R2, R4–R6); wire edges `proto123-package → proto123-model, proto123-value, proto123-coord, miniz_oxide, crc32fast, quick-xml`, `proto123-ods → proto123-package, proto123-formula, proto123-model, proto123-value, proto123-coord`, `proto123-xlsx` same as ods, `proto123-csv → proto123-package, proto123-formula, proto123-model, proto123-value, proto123-coord`; verify `cargo build --workspace` and `cargo build --target wasm32-unknown-unknown -p proto123-package -p proto123-ods -p proto123-xlsx -p proto123-csv`
- [X] T003 [P] Add seeded tests in `xtask/tests/it/layers.rs`: `proto123-package` is L3 and `proto123-ods → proto123-package` (same layer, acyclic) passes; `xtask → proto123-testkit` as a normal dependency passes; `proto123-engine → proto123-testkit` as a normal dependency is still rejected; `proto123-ods → proto123-engine` (upward) is rejected (research R3, R21)
- [X] T004 Update `xtask/src/layers.rs`: register `proto123-package` as L3 in `LAYERS`, and relax the Support rule so `proto123-testkit` may be a normal dependency of a Tooling crate only; make T003 pass with `cargo test -p xtask`
- [X] T005 [P] Update `AGENTS.md` "This repository" workspace layout: add `crates/proto123-package` under L3 (ZIP container, read limits, guarded XML reader) and note that Support may be a normal dependency of Tooling only (plan Complexity Tracking)

**Checkpoint**: `cargo xtask layers` exits 0; the four new crates build on both targets.

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: The move-only commits, typed values, the extended formula language, the multi-sheet model/graph/undo unit, and the engine's I/O protocol skeleton. Every story builds on these.

**⚠️ CRITICAL**: No user story work can begin until this phase is complete.

### Moves (no behavior change, own commits)

- [X] T006 Run the full Spec 001 test suite (`cargo test --workspace`) and record that it passes before the moves, so T007 and T008 can be checked as pure moves
- [X] T007 Rename `CalcSheet` → `CalcBook` and `SheetSource` → `BookSource` in `crates/proto123-calc/src/lib.rs` and every user (`crates/proto123-engine/src/`, `crates/proto123-testkit/src/`, all `tests/it/` modules); no behavior change; `cargo test --workspace` passes; own commit (research R12)
- [X] T008 Move `is_plain_number` and the plain-number `f64` parse out of `crates/proto123-engine/src/entry.rs` into `crates/proto123-value/src/parse.rs` as `pub fn parse_plain_number(&str) -> Option<f64>` (Spec 001 FR-004 rule unchanged), re-export it from `crates/proto123-value/src/lib.rs`, and call it from `entry.rs`; `cargo test --workspace` passes; own commit (`data-model.md` "Parsing helpers moved here")

### Values (L0)

- [X] T009 [P] Write tests in `crates/proto123-value/tests/it/typed.rs` (register in `main.rs`): every row of the FR-034 display table (grid, formula bar, tag) including `#` fill on overflow; `Date` serial ↔ calendar against `1899-12-30`; `DD-MMM-YY` English (`26-Nov-26`); ISO date and date-time parse/print with fractional seconds to µs; clock times `H:MM`, `HH:MM:SS.fff`; durations `PT12H30M00S`, `-PT1H`, `PT36H` (shows `36:00:00`), and `P1DT2H` reads as `26:00:00`, and `P1M` and `P1Y` are rejected; `Value::Text` at exactly 32,767 code points accepted and 32,768 refused; non-finite `TypedNumber` refused
- [X] T010 Add `TypedNumber`, `NumKind`, `CurrencyCode`, `MAX_TEXT`, and `Value::Typed` to `crates/proto123-value/src/lib.rs` per `data-model.md` `TypedNumber.kind`, `TypedNumber.value`, `CurrencyCode`, and `Value.Text`; add the `chrono` dependency to `crates/proto123-value/Cargo.toml`; `Typed` acts as its number wherever `Value::Number` is read (research R13)
- [X] T011 Implement `crates/proto123-value/src/datetime.rs`: `parse_iso_date`, `parse_iso_datetime`, `parse_clock_time`, `parse_iso_duration`, `format_iso_date`, `format_iso_datetime`, `format_iso_duration`, `serial_to_date`, `date_to_serial`, and the `DD-MMM-YY` formatter, all calendar steps through `chrono` (AGENTS rule 12, research R5); duration text is plain h/m/s arithmetic
- [X] T012 Implement typed display in `crates/proto123-value/src/display.rs`: grid text, formula-bar text, and control-line tag for every `NumKind` per `data-model.md` "Display additions", reusing `format_general` for `Percent` and Spec 001 overflow rules; make T009 pass

### Formula language (L1)

- [X] T013 [P] Write parse/print tests in `crates/proto123-formula/tests/it/parse.rs`: string literals with `""`; `&`; `= <> < <= > >=`; postfix `%`; zero-argument and dotted calls (`NOW()`, `F.DIST(1)`); sheet prefixes `Sheet2!A1`, `'Costs 2026'!B2`, `$Sheet2!A1`, `Jan:Mar!B2:C4`, `'It''s'!A1`, unquoted Unicode `Março!A1`; `Sheet1!A1:Sheet2!B2` is a syntax error; the contracts/formula-grammar.md §1 precedence examples (`-2^2`, `2^3^2`, `-50%`, `2^50%`, `1+2&3`, `1<2=TRUE`); canonical printing quotes `'A1'!B2`, `'TRUE'!A1`, `'Costs 2026'!B2`, and prints `Sheet_1.x!A1` bare; a string literal over 32,767 code points is a syntax diagnostic
- [X] T014 [P] Write evaluation tests in `crates/proto123-formula/tests/it/eval.rs`: every quickstart §2 exact value (`="a"&1` → `a1`, `=1+2&3` → `33`, `="A"="a"` → `TRUE`, `=1<"a"` → `TRUE`, `="a"<TRUE` → `TRUE`, `=50%` → `0.5`, `=-50%` → `-0.5`, `=2^50%` → `1.41421356237310`, `=NOW()` → `#NAME?` with text kept); Empty against Number and Text; `FALSE < TRUE`; leftmost error wins for every new operator; arithmetic on text → `#VALUE!`; missing sheet → `#REF!`; `Ref` with `Across` → `#VALUE!`; `SUM(Jan:Mar!B2)` sheet by sheet; `&` past 32,767 → `#VALUE!` with a length-only check proven by a test `CellSource` returning a 20,000-char text twice (no allocation of the joined text)
- [X] T015 [P] Write OpenFormula tests in `crates/proto123-formula/tests/it/openformula.rs`: every row of the contracts/formula-grammar.md §4 table in both directions; `[Sheet1.A1:.B2]` uses the start sheet; `[.#REF!]` and `[#REF!]` read as `#REF!`; `TRUE()` reads as Bool; `~`, `!`, `{`, `[.A:.A]`, `[.1:.1]`, a bare named expression, and `['file:x.ods'#$Sheet1.A1]` return `Unsupported`; malformed text returns `Syntax`; property test `parse_of(print_of(e)) == e` over every AST produced by parsing the T013 corpus
- [X] T016 Extend `crates/proto123-formula/src/ast.rs`: `Expr::{Text, Bool, ErrorLit}`, `Ref`/`Range` with `sheet: Option<SheetSpan>`, `UnOp::Percent`, `BinOp::{Concat, Eq, Ne, Lt, Le, Gt, Ge}`, `Call` with possibly empty `args`; add `SheetRef` and `SheetSpan` per `data-model.md` `SheetRef.name`, `SheetRef.abs`, and `SheetSpan`
- [X] T017 Extend `crates/proto123-formula/src/lexer.rs` and `crates/proto123-formula/src/parser.rs` with `Flavour::Canonical` per contracts/formula-grammar.md §1 and the binding powers in research R15; add `Formula::parse(body, Flavour)` in `crates/proto123-formula/src/lib.rs`, keeping Spec 001 limits (8,192 chars, nesting 256)
- [X] T018 Extend `crates/proto123-formula/src/print.rs` with canonical printing of strings, the new operators, upper-case dotted names, and the sheet-name quoting rule (research R15, contracts/formula-grammar.md §1 "Canonical printing"); make T013 pass
- [X] T019 Extend `crates/proto123-formula/src/eval.rs`: `evaluate(expr, host: SheetId, src: &dyn CellSource)`; `CellSource` gains `resolve(name)`, `span(a, b)`, and sheet-qualified `value` and `for_each_in_range`; implement the contracts/formula-grammar.md §3 table, with Text and Bool results; make T014 pass
- [X] T020 Implement `crates/proto123-formula/src/openformula.rs`: `parse_of(&str) -> Result<Expr, OfError>` with `OfError::{Unsupported(Construct), Syntax}` and `print_of(&Expr) -> String` per contracts/formula-grammar.md §4, including OpenFormula sheet-name quoting; make T015 pass
- [X] T021 [P] Write tests in `crates/proto123-formula/tests/it/shift.rs`: `rename_sheet` examples from contracts/formula-grammar.md §5 (`'Costs 2026'!B2*2` → `Costs!B2*2`, `SUM(Jan:Mar!B2)` with `Mar` → `Q1 end`), `abs` kept, `None` when the old name is absent, case-insensitive match; `remap_move` redirects sheet-less references only when `host_is_moved_sheet`, and references naming the moved sheet from any host; `sheet_names()` lists each name once
- [X] T022 Implement `Formula::sheet_names`, `Formula::rename_sheet`, and the `remap_move` host context `{ host_is_moved_sheet, moved_sheet }` in `crates/proto123-formula/src/rewrite.rs` and `crates/proto123-formula/src/refs.rs` per `data-model.md` "Formula (changed)"; make T021 pass
- [X] T023 Add `ProtectedFormula` in `crates/proto123-formula/src/protected.rs` per `data-model.md` `ProtectedFormula.source`, with `formula_bar_text()` (`=` + text after the first `:=`, or the whole value) and value `#NAME?`; it exposes no shift, remap, or rename

### Model (L1)

- [X] T024 [P] Write tests in `crates/proto123-model/tests/it/workbook.rs`: `check_new_name` returns each `NameRule` (empty, 101 code points, duplicate ignoring case, each of `[ ] * ? : / \`, leading and trailing `'`) and accepts the old name for `except`; `find` ignores case; `next_default_name` picks the smallest unused `SheetN`; `span` returns tab order for reversed ends and `None` for a missing end; ids are never reused after remove; more than 256 sheets refused; `same_content` treats labels with different prefixes but equal text and alignment as equal and compares numbers bit-for-bit (`-0` ≠ `0`); `ColWidth` accepts `0.889in` and rejects `1e2in`, `-1cm`, `3em`
- [X] T025 Extend `CellContent` in `crates/proto123-model/src/content.rs` with `Bool`, `Typed`, and `Protected`, and add `same_content`, per `data-model.md` `CellContent.Label.text` (research R16, R17)
- [X] T026 Implement `crates/proto123-model/src/workbook.rs`: `Worksheet`, `ColumnRuns`, `ColumnRun`, `ColWidth`, `DocMeta`, and the multi-sheet `Workbook` with every listed operation and `check_new_name`, per `data-model.md` `Worksheet.id`, `Worksheet.name`, `Worksheet.columns`, `ColumnRun.width`, `Workbook.sheets`, `Workbook.next_id`, `Workbook.meta`, and `NameRule`; replace the single-sheet `Workbook` in `crates/proto123-model/src/lib.rs` and update every caller; make T024 pass

### Calculation and undo (L2)

- [X] T027 [P] Write tests in `crates/proto123-calc/tests/it/sheets.rs` (register in `main.rs`): an edit on `Costs 2026!B2` recalculates `Income!A1` and only its dependents (count recalculated cells); `=Missing!A1` is `#REF!`; a cycle `Jan!A1 → Feb!A1 → Mar!A1 → Jan!A1` gives `#CIRC!` on all three; `SUM(Jan:Mar!B2)` adds three sheets and recalculates when `Feb!B2` changes; `from_workbook` evaluates each formula exactly once in topological order
- [X] T028 Rework `crates/proto123-calc/src/graph.rs` to `CellKey` keys per `data-model.md` `DependencyGraph.precedents`, `DependencyGraph.cell_dependents`, `DependencyGraph.range_dependents`, and `DependencyGraph.name_dependents` (the invariant there), expanding a range across sheets to one entry per covered sheet (research R11)
- [X] T029 Rework `CalcBook` in `crates/proto123-calc/src/lib.rs`: `BookSource` implements the new `CellSource`; `apply(&[(SheetId, CellAddr, Option<CellContent>)])`; `from_workbook(Workbook) -> (CalcBook, RecalcReport)` with one-pass graph build and one topological evaluation; make T027 pass
- [X] T030 [P] Write tests in `crates/proto123-ops/tests/it/ops.rs` and `crates/proto123-ops/tests/it/undo.rs`: Erase/Copy/Move produce one `Step` on the active sheet; Copy keeps the sheet part of cross-sheet references; Move redirects `Income!=Costs!A1` when `Costs!A1` moves, and leaves sheet-less references on other sheets alone; Move leaves `SUM(Jan:Mar!B2)` unchanged when `B2` on the active sheet moves (FR-062); undo/redo of each `Step` restores cells on every sheet it touched
- [X] T031 Replace `CellDelta` with `Step` and `SheetCellChange` in `crates/proto123-ops/src/delta.rs` per `data-model.md` `Step.cells` and `Step.structure` (the `SheetChange` variants are declared here and applied in US2); update `UndoStack` in `crates/proto123-ops/src/undo.rs` (capacity 1,000) and Erase/Copy/Move in `crates/proto123-ops/src/ops.rs` for multiple sheets (FR-005); make T030 pass

### Engine core (L4) and display

- [X] T032 Make `Command` derive `Clone` (not `Copy`) in `crates/proto123-engine/src/command.rs`; add `StatusArgs` (`name`, `sheet`, `count`, `total`, `limit`, `line`, `kinds`, `code`, `detail`) to `Status` and `{…}` placeholder filling in `crates/proto123-engine/src/strings.rs`, with `detail` cut to 200 characters and control characters removed (research R25); tests in `crates/proto123-engine/tests/it/status.rs`
- [X] T033 Generalize `Prompt` in `crates/proto123-engine/src/prompt.rs` to `Confirm { kind: ConfirmKind, focus }` and `Text { kind: TextKind, text, caret, focus, diag }` per `data-model.md` `Prompt`, `ConfirmKind`, `Then`, and `TextKind`, with every `Confirm` defaulting to No; turn Spec 001 `ConfirmNew` into `Confirm { kind: Discard(New) }`; update `crates/proto123-tui/src/render.rs` and `crates/proto123-tui/src/input.rs` (Text prompt field drawing, caret placement by click, hover and click on every button, FR-019); tests in `crates/proto123-tui/tests/it/input.rs` (a click inside a `Text` field moves the caret to the character under it, clamped to the text end; a click on each `Confirm` and `Text` button runs it) and `crates/proto123-tui/tests/it/render.rs` (hover highlight on every button, caret drawn at its position); all Spec 001 prompt tests stay green
- [X] T034 Add per-sheet views and the active sheet to the session in `crates/proto123-engine/src/sheets.rs` and `crates/proto123-engine/src/session.rs` per `data-model.md` `SheetView.active`, `SheetView.anchor`, and `SheetView.viewport`; edits, navigation, Range commands, and prompts act on the active sheet (FR-002); sheet commands themselves land in US2
- [X] T035 Add `crates/proto123-engine/src/document.rs` per `data-model.md` `Document.name`, `Document.source`, `Document.format`, `Document.unsaved`, and `Document.revision`, with `proposed_ods_name()`; set `unsaved` and increment `revision` on every applied step including undo and redo, per the `data-model.md` "Unsaved flag" state machine; change the `file.newWorkbook` confirmation condition to `unsaved` (FR-015)
- [X] T036 Refuse committing a typed entry longer than `MAX_TEXT` with `diag.textTooLong`, keeping the editor open, in `crates/proto123-engine/src/entry.rs` and `crates/proto123-engine/src/edit.rs` (FR-063); test in `crates/proto123-engine/tests/it/entry.rs`
- [X] T037 [P] Write I/O protocol tests in `crates/proto123-engine/tests/it/io.rs` (register in `main.rs`): `take_effects(now)` returns effects in queue order and empties the queue; a result with a stale or unknown token changes nothing (compare `CalcBook`, `UndoStack`, `unsaved`); only one `Pending` at a time; every `unsaved` transition queues `UnsavedChanged(bool)` exactly once; tokens stay below 2⁵³
- [X] T038 Implement `crates/proto123-engine/src/io.rs`: `Intent`, `Effect` (every variant in contracts/host-io.md §2), `IoError` codes (§4), `UtcMillis`, `Pending` per `data-model.md` `PendingIo` and `Pending.kind`, token issuance, `Session::take_effects(now)`, and the registered result commands `io.loaded`, `io.failed`, `io.written`, `io.pushed`, `io.pickerCancelled`, `io.cancel` with stale-token rejection and `io.failed` status reporting; result handling for each effect kind is filled in by its story; make T037 pass
- [X] T039 Add `HostKind` and change `Session::new(theme, HostKind)` in `crates/proto123-engine/src/session.rs` (research R8); update `apps/proto123-wasm/src/bridge.rs` (`Web`), `apps/proto123-term/src/lib.rs` (`Native`), and `crates/proto123-testkit/src/` callers
- [X] T040 Show typed, Boolean, and protected cells per FR-034 and FR-054: formula-bar text and control-line tag from `proto123-value` in `crates/proto123-engine/src/session.rs`; grid text in `crates/proto123-tui/src/render.rs` with Text formula results left-aligned, Bool results `TRUE`/`FALSE`, and control characters drawn as spaces (research R17); tests in `crates/proto123-tui/tests/it/cells.rs`

### Hosts and test harness

- [X] T041 Implement `FakeHost` in `crates/proto123-testkit/src/fake_host.rs` per contracts/host-io.md §6 (files, urls, picks, push behavior, fixed clock, recorded effects) and a two-`HostKind` scenario runner in `crates/proto123-testkit/src/scenarios/s002/mod.rs` that asserts identical end state except declared FR-051 differences; wire it into `crates/proto123-testkit/tests/it/suite.rs`
- [X] T042 Change every event export in `apps/proto123-wasm/src/bridge.rs` to return `Reply { announce, consumed, effects }` and take `now_ms`, add the `WebEffect` getters, and report `consumed` from the `InputMapper` in `crates/proto123-tui/src/input.rs` (contracts/wasm-bridge.md §2); update `web/host.js` to call `preventDefault()` only when `reply.consumed()` (FR-042) and to run each reply's effects through one dispatcher (effect kinds are added by their stories); test the consumed set in `apps/proto123-wasm/tests/it/scenarios.rs`
- [X] T043 Add the effect runner to `apps/proto123-term/src/lib.rs`: after every dispatch batch call `take_effects(SystemTime::now())` and pass effects to an `apps/proto123-term/src/effects.rs` dispatcher (effect kinds are added by their stories)

**Checkpoint**: `cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings` pass; Spec 001 behavior is unchanged on one sheet; the engine can hold several sheets and evaluate cross-sheet formulas.

---

## Phase 3: User Story 1 — Save my work as `.ods` and open it again (Priority: P1) 🎯 MVP

**Goal**: `File → Save` writes a conformant ODF 1.3 package (download on web, atomic file on native), and `File → Open` restores every sheet, value, alignment, and formula.

**Independent Test**: Enter numbers, labels with each alignment, Booleans, and formulas on two sheets; save; start a new session; open the file; every cell's raw content and displayed value match (spec US1). Run `cargo test -p proto123-ods -p proto123-package` and the `s002/us1` scenario on both targets.

### Tests for User Story 1 ⚠️

- [X] T044 [P] [US1] Write ZIP tests in `crates/proto123-package/tests/it/zip.rs`: STORED and DEFLATE round-trip; writer output byte-identical twice for the same DOS time; entry order kept; no extra fields, comments, or data descriptors written; reader accepts data descriptors and ZIP64 records within limits; rejects not-a-ZIP, truncated central directory, CRC mismatch, encrypted flag, unsupported method, duplicate names, overlapping or out-of-bounds entries, more than 4,096 entries, multi-disk; a highly compressible entry stops at the decompression budget with `Limit(Decompressed)`
- [X] T045 [P] [US1] Write XML guard tests in `crates/proto123-package/tests/it/xml.rs`: depth 128 accepted and 129 rejected without recursion; any `DOCTYPE` rejected; only the five predefined entities and valid numeric references accepted (surrogates and non-characters rejected); UTF-16 BOM and `encoding="ISO-8859-1"` rejected; ODF elements found by namespace URI when a file uses other prefixes
- [X] T046 [P] [US1] Write `.ods` writer tests in `crates/proto123-ods/tests/it/write.rs`: output passes `proto123_testkit::odf::validate` (T049); every row of the contracts/ods-mapping.md §2 cell table, including formula cached results for Number, Text, Bool, Error, and Empty; number text for `0.1`, `-0`, `1e300`, `1.5e-7`; row and column repeats (FR-025); empty sheet and empty workbook shapes; `\n`, tabs, and runs of spaces as `<text:p>`, `<text:tab/>`, `<text:s text:c>`; `meta.xml` generator `Proto123/<version>`, `dc:date` from `SaveMeta`, kept creation date; two writes with the same `SaveMeta` are byte-identical (FR-028); 10 far-corner cells save under 20 KB (SC-005); a golden test: a fixed three-sheet workbook with every content kind and a fixed `SaveMeta` equals the committed `crates/proto123-ods/tests/it/golden/writer.ods` byte for byte, which catches per-process ordering (FR-028; add its `ATTRIBUTION.md` row: generated by Proto123's own writer, original work)
- [X] T047 [P] [US1] Write `.ods` reader and round-trip tests in `crates/proto123-ods/tests/it/roundtrip.rs`: write → read is `same_content` for every content kind, alignment, and formula (same-sheet, cross-sheet, quoted, absolute sheet, range, across sheets) on three sheets; column widths and creation date survive; repeated formula cells are shifted by offset; grouped rows and columns read as ungrouped; empty repeats past the grid edge load with no cells; each §3 package rule error (`MimetypeNotFirst`, `MimetypeCompressed`, `MimetypeExtraField`, `MimetypeWrongBytes`, `NotSpreadsheet`, `EncryptedPackage`, `ManifestMismatch`, `DuplicateSheetName`, `BadValue`) built with `proto123-package`'s writer; `oooc:=[.A1]+1`, `msoxl:=A1+1`, and the syntax error `of:=[.A1` load as their cached value and count in `formulas_as_values`, while `of:=[.A1]~[.B1]` is `Protected` (contracts/ods-mapping.md §3 rule 6)
- [X] T048 [P] [US1] Write engine save/open tests in `crates/proto123-engine/tests/it/files.rs`: Save prompt prefilled `workbook.ods`, then `<name>.ods` after an open; `.ods` appended case-insensitively; empty name keeps the prompt with `diag.fileName.empty`; native queues `WriteFile { path, source, overwrite: false }`; `io.failed(exists)` opens `Confirm(Overwrite)` focused on No; `io.written` clears `unsaved` (unless `revision` moved after capture) and sets `Document.source`; any other `io.failed` keeps `CalcBook`, `UndoStack`, and `unsaved` unchanged (SC-009); web queues `Download` with bytes stamped from `now` and clears `unsaved`; native Open queues `ReadFile` from the `OpenPath` prompt, web Open queues `PickFile`; a successful `io.loaded` of `.ods` bytes leaves sheet 1 active at `A1`, empty undo history, `unsaved = false`, and a status naming the document; `Ctrl+Z` after it reports nothing to undo (FR-020); `Reply.announce` carries the saved, downloaded, and loaded messages (FR-045)

### Implementation for User Story 1

- [X] T049 [P] [US1] Implement the ODF package validator in `crates/proto123-testkit/src/odf.rs`: every FR-023 rule as a named violation (`mimetype must be first`, `mimetype must be STORED`, `mimetype has extra field`, `mimetype bytes`, missing or ill-formed part, manifest lists missing part or omits a part, manifest version, root `office:version="1.3"`, namespaces from `docs/odf-conformance.md` §2, `table:formula` without `of:=`); seeded-defect tests in `crates/proto123-testkit/tests/it/odf.rs`
- [X] T050 [US1] Implement `crates/proto123-package/src/limits.rs` and `crates/proto123-package/src/error.rs`: `ReadLimits` with defaults per `data-model.md` `ReadLimits.input_bytes`, `ReadLimits.decompressed_bytes`, `ReadLimits.xml_depth`, `ReadLimits.zip_entries`, `ReadLimits.sheets`, `ReadLimits.cells`, `ReadLimits.text_chars`; `Budget`, `PackageError`, and `LimitKind` per `data-model.md` `Budget`, `PackageError`, and `LimitKind`
- [X] T051 [US1] Implement the ZIP reader in `crates/proto123-package/src/zip_read.rs` (`Package::open`, `Package::read`, `first_local_name`, central directory as truth, streaming `miniz_oxide` inflate counted against `Budget` per output chunk, CRC-32 via `crc32fast`) per research R2; make the reader half of T044 pass
- [X] T052 [US1] Implement `PackageWriter` in `crates/proto123-package/src/zip_write.rs` (`add_stored`, `add_deflated` at level 6, `finish(dos_time)`, UTF-8 flag only for non-ASCII names) per research R2 "Writer determinism"; make the writer half of T044 pass
- [X] T053 [US1] Implement `GuardedReader` in `crates/proto123-package/src/xml.rs` over `quick_xml::NsReader` with the depth, DTD, entity, encoding, and budget guards of research R4, and re-export `quick_xml::escape::escape`; make T045 pass
- [X] T054 [US1] Add `Loaded`, `LoadReport`, and `LeftOut` (fixed order, research R19) in `crates/proto123-package/src/report.rs` per `data-model.md` `LoadReport.left_out`, `LoadReport.protected_formulas`, `LoadReport.formulas_as_values`, and `LoadReport.unparsed_csv_formulas`, shared by all three readers
- [X] T055 [US1] Implement `write_ods(&Workbook, &SaveMeta) -> Vec<u8>` in `crates/proto123-ods/src/write.rs` with a deterministic string builder (fixed attribute order, escaping incl. `\t` `\n` `\r` in attributes) per contracts/ods-mapping.md §1–§2; make T046 pass
- [X] T056 [US1] Implement `OdsError` per `data-model.md` `OdsError` in `crates/proto123-ods/src/error.rs` and `read_ods(&[u8], &ReadLimits) -> Result<Loaded, OdsError>` in `crates/proto123-ods/src/read.rs` per contracts/ods-mapping.md §3 rules 1–9 (per contracts/ods-mapping.md §3 rule 6: an `of:` body that `parse_of` reports as `Unsupported` becomes `ProtectedFormula` and is counted in `protected_formulas`; other prefixes and `Syntax` bodies become their cached value and are counted in `formulas_as_values`; left-out detection lands in US3), checking the sheet count against `data-model.md` `ReadLimits.sheets` before creating each sheet, non-empty repeats against `ReadLimits.cells` and the grid before creating cells and counting text against `ReadLimits.text_chars`; make T047 pass
- [X] T057 [US1] Implement `crates/proto123-engine/src/files.rs`: `encode(&Workbook, now) -> Vec<u8>` (`SaveMeta` with generator `Proto123/<CARGO_PKG_VERSION>`), `decode(name, bytes) -> Result<(Workbook, LoadReport, SourceFormat), FileError>` for `.ods` (a ZIP whose `mimetype` is the spreadsheet type; other formats return a typed unsupported-format error until US3/US5/US8 add them), document name from the base name; the engine builds `CalcBook::from_workbook` on success; add `proto123-ods` and `proto123-package` to `crates/proto123-engine/Cargo.toml`
- [X] T058 [US1] Implement `file.save` and `file.open` in `crates/proto123-engine/src/file_cmds.rs` per contracts/commands.md "Files" and the `data-model.md` "Save (native)" and "Load" state machines (`SavePath`, `OpenPath`, `Overwrite`), handling `io.loaded`, `io.written`, and `io.pickerCancelled`; add `prompt.savePath`, `prompt.openPath`, `prompt.confirmOverwrite`, `diag.fileName.empty`, `status.saved`, `status.downloaded`, `status.loaded` to `crates/proto123-engine/src/strings.rs`; make T048 pass
- [X] T059 [US1] Add `File → New, Open, Save` to `crates/proto123-engine/src/menu_catalog.rs` (Load URL and Push Server join in US3 and US4), bind `Ctrl+S` and `Ctrl+O` in `crates/proto123-tui/src/input.rs` from `READY`, and keep `cargo xtask menu-commands` green
- [X] T060 [P] [US1] Implement the native file adapter in `apps/proto123-term/src/fs.rs`: `ReadFile` (resolve against the working directory, metadata length vs `max_bytes`, `io.loaded` with the absolute path) and `WriteFile` (exists check against `overwrite` and `source`, temp file `<target>.proto123-tmp-<pid>`, `sync_all`, rename, temp removed on error), mapping OS errors to `IoError` codes only (contracts/native-cli.md "File system rules"); wire into `apps/proto123-term/src/effects.rs`; tests in `apps/proto123-term/tests/it/fs.rs` with a temp directory (failed save leaves the existing file intact, directory target → `invalid_path`, existing other file → `exists`)
- [X] T061 [P] [US1] Implement the web `pick` and `download` effects: add `<input id="picker" type="file" hidden>` to `web/index.html`; in `web/host.js` click the picker synchronously in the same event, check size against `max_bytes`, read `arrayBuffer()`, call `io_loaded`, handle `cancel` with `io_picker_cancelled`, and download via `Blob` + `<a download>` with URL revoke; add `io_loaded`, `io_failed`, `io_picker_cancelled` exports in `apps/proto123-wasm/src/bridge.rs` (contracts/wasm-bridge.md §2–§3); extend `apps/proto123-wasm/tests/it/page.rs` to assert one canvas, `#live`, `#picker`, and the script are the only body elements
- [X] T062 [US1] Write the shared scenario `crates/proto123-testkit/src/scenarios/s002/us1.rs` (start from a two-sheet workbook that `FakeHost` opens, built with `proto123-testkit` builders and `files::encode`, because `sheet.add` and sheet switching land in US2; then through input translation enter numbers, aligned labels, `=TRUE`, and formulas on sheet 1, with sheet 2 keeping its opened content → Save → New → Open → compare with `same_content` and displayed values; overwrite confirmation on native only; failed save leaves state unchanged) and run it through each target's input translation in `apps/proto123-wasm/tests/it/scenarios.rs` and `apps/proto123-term/tests/it/scenarios.rs`

**Checkpoint**: A workbook saves and reopens with identical content on both targets; written packages pass the testkit validator.

---

## Phase 4: User Story 2 — Work across several worksheets (Priority: P1)

**Goal**: Add, rename, and switch sheets by keyboard, menu, and mouse; tab bar with markers and hover; renames rewrite formulas; add and rename are undoable.

**Independent Test**: Add two sheets, rename them, enter `='Costs 2026'!B2*2`, change `B2`, rename `Costs 2026` → `Costs` and see `=Costs!B2*2`; repeat switching with mouse only and keyboard only (spec US2).

### Tests for User Story 2 ⚠️

- [X] T063 [P] [US2] Write engine tests in `crates/proto123-engine/tests/it/sheets.rs`: `sheet.add` names the smallest unused `SheetN`, appends, activates, and is refused at 256 with `diag.sheetLimit`; `next`/`previous` stop at the ends; `select(index)`; each sheet restores its own active cell, selection, and scroll; rename prompt prefilled; each `NameRule` keeps the prompt open with its `diag.sheetName.*`; unchanged name closes with no undo step; rename rewrites formulas on every sheet with values unchanged; `=Missing!A1` recovers when `Missing` is added; undo/redo of add (same `SheetId`) and of rename (name and every formula restored); undoing an add while it is active switches to the sheet before it; switching leaves `undo_len` unchanged; reversed `Mar:Jan!B2` commits as `Jan:Mar!B2`; announcements "`Costs, sheet 2 of 3`", added, renamed (FR-045)
- [X] T064 [P] [US2] Write sheet-set tests in `crates/proto123-calc/tests/it/sheets.rs`: `add_sheet` resolves formulas registered under the new name in `name_dependents`; `rename_sheet` re-resolves both names and recalculates only affected formulas; `remove_sheet` turns references into `#REF!`; an across-sheet range gains a sheet added between its ends
- [X] T065 [P] [US2] Write tab bar tests in `crates/proto123-tui/tests/it/tabs.rs` (register in `main.rs`): `tab_window` starts at tab 0 when everything through the active tab fits, else grows outward from the active tab; markers only on sides with hidden tabs; names over 24 cells cut to 23 plus the ellipsis glyph; `LayoutMap` has `SheetTab(i)`, `AddSheet`, and `TabMarker(Left|Right)` at the drawn cells; active tab uses inverted video plus brackets and stays distinguishable in the mono and ASCII console profiles (frame snapshot in `crates/proto123-tui/tests/it/console.rs`); hover highlight on tabs and `[+]`
- [X] T066 [P] [US2] Write input tests in `crates/proto123-tui/tests/it/input.rs`: `Ctrl+PgDn`/`Ctrl+PgUp` → `sheet.next`/`sheet.previous`; click tab → `sheet.select`; double-click tab → `sheet.select` then `sheet.rename`; click `[+]` → `sheet.add`; click a marker → select the nearest hidden sheet on that side; pointer motion over the bar → `sheet.hover`; all consumed on web

### Implementation for User Story 2

- [X] T067 [US2] Add `add_sheet(index, Worksheet)`, `remove_sheet(id)`, and `rename_sheet(id, new) -> RenameReport` to `CalcBook` in `crates/proto123-calc/src/lib.rs`, re-resolving `name_dependents` and recalculating affected formulas (research R11); make T064 pass
- [X] T068 [US2] Apply and undo `SheetChange::{Add, Rename}` in `crates/proto123-ops/src/delta.rs` and `crates/proto123-ops/src/undo.rs`, and add `ops::add_sheet` and `ops::rename_sheet` in `crates/proto123-ops/src/ops.rs` (rename collects every formula rewrite on every sheet into one `Step`) per `data-model.md` `Step.structure`
- [X] T069 [US2] Implement `sheet.add`, `sheet.next`, `sheet.previous`, `sheet.select`, `sheet.rename` (`Text(SheetName(id))` with `Workbook::check_new_name`), and `sheet.hover` in `crates/proto123-engine/src/sheets.rs` per contracts/commands.md "Sheets"; add a `normalize_spans` helper that swaps reversed across-sheet ends via `Workbook::span`, called on commit in `crates/proto123-engine/src/edit.rs` and after decode in `crates/proto123-engine/src/files.rs` (FR-062); undo of an active added sheet switches back; announcements and string keys `prompt.sheetName`, `diag.sheetLimit`, `diag.sheetName.*`, `status.sheetSwitched`, `status.sheetAdded`, `status.sheetRenamed` in `crates/proto123-engine/src/strings.rs`; make T063 pass
- [X] T070 [US2] Add the `Worksheet` branch (`Add` A, `Rename` R, `Next` N, `Previous` P) to `crates/proto123-engine/src/menu_catalog.rs` with root order File, Edit, Range, Worksheet, View; `cargo xtask menu-commands` passes
- [X] T071 [P] [US2] Add tab marker glyphs (`<`, `>`), the ellipsis glyph (ASCII `~`), and active and hover tab tokens to `GlyphSet` and `ThemeTokens` in `crates/proto123-theme/src/lib.rs` and every built-in theme in `crates/proto123-theme/src/builtin.rs`, meeting the contrast rules (AGENTS rule 22); extend `crates/proto123-theme/tests/it/contrast.rs`
- [X] T072 [US2] Implement `tab_window(names, active, width) -> TabWindow` and the tab bar widget in `crates/proto123-tui/src/tabs.rs`, draw it in the bottom status row from `crates/proto123-tui/src/layout.rs` and `crates/proto123-tui/src/render.rs`, and add `HitTarget::{SheetTab, AddSheet, TabMarker}` in `crates/proto123-tui/src/layout_map.rs` (`data-model.md` "Tab bar layout"); make T065 pass
- [X] T073 [US2] Map `Ctrl+PgDn`, `Ctrl+PgUp`, tab click, double-click, marker click, `[+]` click, and hover in `crates/proto123-tui/src/input.rs`, and translate `Ctrl+PgUp`/`Ctrl+PgDn` in `apps/proto123-term/src/translate.rs` and `apps/proto123-wasm/src/translate.rs`; make T066 pass
- [X] T074 [US2] Write the shared scenario `crates/proto123-testkit/src/scenarios/s002/us2.rs` (spec US2 Independent Test, once keyboard-only and once mouse-only, plus undo/redo of add and rename) and run it on both targets in `apps/proto123-wasm/tests/it/scenarios.rs` and `apps/proto123-term/tests/it/scenarios.rs`
- [X] T075 [US2] Extend `crates/proto123-tui/examples/frame_budget.rs` with `--sheets 3 --cells 10000` measuring a sheet switch and an edit of a cell other sheets depend on, each under 16 ms (SC-008)

**Checkpoint**: Sheets work by keyboard, menu, and mouse on both targets; US1 save/open still round-trips several sheets.

---

## Phase 5: User Story 3 — Open a spreadsheet from my device or from a link (Priority: P1)

**Goal**: Load URL on both targets, discard confirmation, content-first format detection, specific failure reasons with unchanged state, busy and cancel rules, left-out warnings, and Quit with unsaved changes.

**Independent Test**: With unsaved edits, open a valid `.ods`, confirm the discard prompt, see its sheets; repeat with a URL and a corrupt file; the corrupt file leaves the workbook, undo history, and unsaved state untouched (spec US3). CSV opening (scenario 7) is verified once US5 lands.

### Tests for User Story 3 ⚠️

- [X] T076 [P] [US3] Write URL tests in `crates/proto123-engine/tests/it/url.rs` (register in `main.rs`): RFC 3986 §5.2 resolution examples including dot segments, query and fragment; origin with default ports 80/443 and lower-case host; a non-ASCII host never matches the page origin; only `http`/`https`; malformed URLs give `diag.url.*`; percent-decoding of the `file` query parameter and of the last path segment for the document name
- [X] T077 [P] [US3] Write engine load tests in `crates/proto123-engine/tests/it/load.rs` (register in `main.rs`): New, Open, and Load URL show `Confirm(Discard(…))` focused on No when `unsaved`, and No or `Esc` changes nothing; each failure path — `not_found`, `permission`, `network`, `http 404`, `too_large`, cross-origin refused, corrupt package, over a limit, unsupported type — shows its specific reason and leaves `CalcBook`, `UndoStack`, and `unsaved` equal to before (SC-009); a second Open or Load URL while pending → `status.ioBusy`; `Esc` during a fetch queues `CancelFetch`, shows `status.loadCancelled`, and the late `io.loaded` is ignored; detection per research R18 for ODF text documents, other ZIPs, OOXML kinds, compound files, and extension mismatches; a file with left-out content shows one deterministic `status.loadedWithWarning`; a `not-a-zip.ods` that holds plain ASCII text is rejected as not a valid package, not loaded as CSV (research R18); a commit, Range Erase, `sheet.add`, or `Ctrl+Z` while a fetch is pending → `status.ioBusy` with no change, while arrow keys still move (FR-039); load start and each failure are announced in `Reply.announce` (FR-045)
- [X] T078 [P] [US3] Write left-out tests in `crates/proto123-ods/tests/it/leftout.rs` (register in `main.rs`): one package per contracts/ods-mapping.md §5 trigger reports exactly that kind; a plain package with default styles, optimal row heights, and `settings.xml` reports nothing; a protected formula is counted and re-saved byte-for-byte in `table:formula`
- [X] T079 [P] [US3] Write native HTTP tests in `apps/proto123-term/tests/it/http.rs` (register in `main.rs`) against a `std::net::TcpListener` server on `127.0.0.1`: GET 200 → `io.loaded` with the last path segment as name; 404 → `http { status: 404 }`; a body over `max_bytes` → `too_large`; a stalled server → `timeout` with the adapter's timeout set low for the test; a cancelled token's late result is dropped
- [X] T080 [P] [US3] Write quit tests in `crates/proto123-engine/tests/it/load.rs`: `app.quit` with no unsaved changes queues `Effect::Quit`; with unsaved changes it opens `Confirm(Quit)` focused on No; on `HostKind::Web` `Ctrl+Q` is not mapped and not consumed; `/File Quit` runs `app.quit` on native, and the web `File` branch has no `Quit` entry; with a `Push` pending, `app.quit` shows `status.ioBusy` and queues nothing, and with a `Fetch` pending it still quits

### Implementation for User Story 3

- [X] T081 [US3] Implement `crates/proto123-engine/src/url.rs` per research R9 (parse, resolve, origin, percent-decoding, document name); make T076 pass
- [X] T082 [US3] Complete `files::detect` in `crates/proto123-engine/src/files.rs` per research R18 (ODF spreadsheet vs other ODF, OOXML by main content type and strict namespace, compound-file signature with the UTF-16LE `EncryptedPackage` check, other ZIP, a non-package file whose extension names a package format → not a valid package, else CSV/TSV by extension), returning typed errors with a catalog key per unsupported kind (FR-058); CSV and `.xlsx` routes call the decoders added in US5 and US8
- [X] T083 [US3] Implement left-out detection per contracts/ods-mapping.md §5 in `crates/proto123-ods/src/leftout.rs`, called from `crates/proto123-ods/src/read.rs`; make T078 pass
- [X] T084 [US3] Implement `file.loadUrl` (`Text(Url)` prefilled `https://` on native, empty on web; web resolves against `page_url`, checks the origin, and picks `SameOrigin` or `Cors`; native accepts only absolute `http`/`https`), `Confirm(Discard(Then))` before New, Open, and Load URL, the busy rule (including refusing mutating commands while a `Fetch` or `ReadFile` is pending, contracts/host-io.md §5), and `io.cancel` on `Esc` during a fetch in `crates/proto123-engine/src/file_cmds.rs` and `crates/proto123-engine/src/io.rs`, per the `data-model.md` "Load" state machine and contracts/host-io.md §5
- [X] T085 [US3] Add the load warning (`status.loadedWithWarning` with `kinds` from catalog keys in `LeftOut` order, protected-formula, value-replaced, and CSV-unparsed counts) and catalog keys for every `IoError` code, `LimitKind`, unsupported kind, and `LeftOut` kind, plus `prompt.url`, `prompt.confirmDiscard`, `diag.url.*`, `status.loading`, `status.loadCancelled`, `status.crossOriginRefused`, `status.ioBusy` in `crates/proto123-engine/src/strings.rs` (FR-022, FR-044, FR-060: formats named factually); make T077 pass
- [X] T086 [US3] Add `File → Load URL` (L) to `crates/proto123-engine/src/menu_catalog.rs`; `cargo xtask menu-commands` passes
- [X] T087 [US3] Implement `app.quit` in `crates/proto123-engine/src/file_cmds.rs` (native only, `status.ioBusy` while a `Push` is pending, `Confirm(Quit)` when unsaved, `Effect::Quit`), map `Ctrl+Q` to it in `READY` only for `HostKind::Native` in `crates/proto123-tui/src/input.rs`, and replace the local `Ctrl+Q` handling in `apps/proto123-term/src/lib.rs` with `Effect::Quit`; split the catalog per `data-model.md` "Menu catalog (changed)": `catalog(HostKind)` in `crates/proto123-engine/src/menu_catalog.rs` with native-only `File → Quit` (Q) as the last `File` entry, every reader in `crates/proto123-engine/src/menu.rs`, `crates/proto123-engine/src/announce.rs`, `crates/proto123-tui/src/render.rs`, and the engine tests switched to `catalog(session.host_kind())`, and `xtask/src/menu.rs` verifying both trees and naming the tree in each violation; add `prompt.confirmQuit`; make T080 pass
- [X] T088 [US3] Implement the native HTTP worker in `apps/proto123-term/src/http.rs`: install the `rustls` ring provider at startup, `ureq` agent with a 30-second global timeout, at most 10 redirects, body read limit `max_bytes + 1`, result over an `mpsc` channel, errors mapped to `IoError` codes with no URL or library text (FR-040); add `ureq` and `rustls` to `apps/proto123-term/Cargo.toml`; make T079 pass
- [X] T089 [US3] Change the native loop in `apps/proto123-term/src/lib.rs` to block on `event::read()` when nothing is pending and to alternate `event::poll(50 ms)` with `try_recv()` while a fetch or push is pending, dispatching `io.*` results as they arrive (research R23)
- [X] T090 [P] [US3] Implement the web `fetch`, `cancelFetch`, and `unsaved` effects in `web/host.js`: `fetch(url, { mode, credentials: "same-origin", signal })`, streaming read aborted past `max_bytes`, non-2xx → `io_failed("http", status)`, `TypeError` → `network`, `AbortController` per token, and a `beforeunload` listener toggled by `unsaved` (FR-061); `apps/proto123-wasm/src/bridge.rs` maps unknown codes to `network`
- [X] T091 [US3] Write the shared scenario `crates/proto123-testkit/src/scenarios/s002/us3.rs` (discard confirmation, open `.ods` from a path or pick, load from a URL, each failure path with unchanged state, busy refusal, `Esc` cancel) and run it on both targets in `apps/proto123-wasm/tests/it/scenarios.rs` and `apps/proto123-term/tests/it/scenarios.rs`

**Checkpoint**: All P1 stories work on both targets. MVP complete: save, open, URL load, and sheets.

---

## Phase 6: User Story 4 — Host Proto123 next to my spreadsheets and save back to my server (Priority: P2)

**Goal**: Startup loading (`?file=`, `initialFileUrl`, native argument), same-origin default, and `File → Push Server` to a host-page callback or a native endpoint.

**Independent Test**: Serve the static build next to a sample `.ods`, open `?file=` to it, configure an `onSaveOds` that records its input, run Push Server, and compare with a local save at the same time; a failing callback shows its message (spec US4).

### Tests for User Story 4 ⚠️

- [X] T092 [P] [US4] Write engine tests in `crates/proto123-engine/tests/it/startup.rs` (register in `main.rs`): `session.start` with `?file=/data/a.ods` queues a same-origin `Fetch`; `initial_file` is used only without `?file=`; a cross-origin `?file=` with `allow_cross_origin = false` queues nothing and shows `status.crossOriginRefused`, and with `true` queues a `Cors` fetch; a failed startup load leaves the empty workbook with the reason; native `startup_source` queues `ReadFile` for a path and `Fetch` for an `http(s)` URL; Push Server not configured → `status.pushNotConfigured` and no effect; pending → `status.ioBusy`; push bytes equal `encode` at the same `now`; an edit while pending does not change the queued bytes; `io.pushed(Ok)` clears `unsaved` when nothing changed after capture; `io.pushed(Err)` shows the message cut to 200 characters with control characters removed; an edit while a push is pending, then `io.pushed(Ok)` → `unsaved` stays true and no `UnsavedChanged` is queued (FR-015); pushing, pushed, and push failed are announced (FR-045)
- [X] T093 [P] [US4] Write argument tests in `apps/proto123-term/tests/it/lifecycle.rs`: one positional `FILE|URL` accepted; a second positional exits 2; `--push-url` must be absolute `http`/`https`; `--push-method` or `--push-token-env` without `--push-url` exits 2; `--help` lists the new options (contracts/native-cli.md)
- [X] T094 [P] [US4] Write push tests in `apps/proto123-term/tests/it/http.rs`: `PUT` and `POST` send the body, `Content-Type: application/vnd.oasis.opendocument.spreadsheet`, and `Content-Disposition: attachment; filename="<name>.ods"`; `Authorization: Bearer <token>` only when the named variable is set and non-empty; non-2xx → `http { status }`; the token value never appears in any `io.*` command, status, or error text (FR-040)

### Implementation for User Story 4

- [X] T095 [US4] Implement `StartupConfig` and `session.start` in `crates/proto123-engine/src/io.rs` per `data-model.md` `StartupConfig.page_url`, `StartupConfig.initial_file`, `StartupConfig.allow_cross_origin`, `StartupConfig.push_configured`, and `StartupConfig.startup_source`, with the startup rules of contracts/host-io.md §5
- [X] T096 [US4] Implement `file.pushServer` (`Effect::Push` with bytes captured at drain, `io.pushed` handling) in `crates/proto123-engine/src/file_cmds.rs`, add `File → Push Server` (P) to both `File` lists in `crates/proto123-engine/src/menu_catalog.rs`, and add `status.pushing`, `status.pushed`, `status.pushFailed`, `status.pushNotConfigured` to `crates/proto123-engine/src/strings.rs`; assert the final `File` branch order New, Open, Load URL, Save, Push Server, then Quit on native (FR-014); make T092 pass
- [X] T097 [US4] Change `start` in `apps/proto123-wasm/src/bridge.rs` to the contracts/wasm-bridge.md §2 signature and add `io_pushed`; in `web/host.js` read `location.href` and `window.PROTO123_CONFIG` (`initialFileUrl`, `allowCrossOriginFiles`, `onSaveOds`) once at boot, run startup effects, and implement the `push` effect (`await onSaveOds(bytes, name)`, rejection or exception → `io_pushed(false, String(err?.message ?? err))`)
- [X] T098 [US4] Extend `apps/proto123-term/src/args.rs` with the positional `FILE|URL`, `--push-url`, `--push-method`, and `--push-token-env`; read the token once into adapter memory; add the push request to `apps/proto123-term/src/http.rs`; dispatch `session.start` with `push_configured` and `startup_source` from `apps/proto123-term/src/lib.rs`; make T093 and T094 pass
- [X] T099 [US4] Write the startup-and-push scenario `crates/proto123-testkit/src/scenarios/s002/us4.rs` (register it in `s002/mod.rs`) covering `?file=` on web and the positional argument on native (declared FR-051 differences), and push success and failure on both targets

**Checkpoint**: A site owner can link `?file=` and receive pushed bytes; native push works with an optional bearer token that never shows.

---

## Phase 7: User Story 5 — Import data from CSV or TSV (Priority: P2)

**Goal**: RFC 4180 CSV/TSV import with FR-031 classification and line-numbered errors; saving proposes `<base>.ods`.

**Independent Test**: Open `corpus/valid/classify.csv` and `classify.tsv`, compare every cell with its `.expect`, save as `.ods`, and reopen with identical content (spec US5, SC-011).

### Tests for User Story 5 ⚠️

- [X] T100 [P] [US5] Write classification tests in `crates/proto123-csv/tests/it/classify.rs`: each row of contracts/csv-import.md §2 in order, with and without quotes; spaces trimmed for rows 4–7 only; `007` text, `0` and `0.5` numbers; `'x` → `x`; an unparsable `=` formula stays text and is counted; doubled quotes, delimiters, and line breaks inside quotes; text after a closing quote appended; BOM skipped; CRLF and LF; lone `\r` is data; ragged rows; empty input → one empty sheet; comma vs tab by `Delimiter`; sheet name from the base name or `Sheet1`
- [X] T101 [P] [US5] Write error tests in `crates/proto123-csv/tests/it/errors.rs`: `UnterminatedQuote` names the line where the field began; `InvalidUtf8` names the line of the first bad byte; `TooManyRows`, `TooManyColumns`, `TextTooLong`, `TooManyCells`, `InputTooLarge` each name their line

### Implementation for User Story 5

- [X] T102 [US5] Implement `read_csv(&[u8], Delimiter, sheet_name, &ReadLimits) -> Result<Loaded, CsvError>` in `crates/proto123-csv/src/lib.rs`, the RFC 4180 tokenizer in `crates/proto123-csv/src/parse.rs`, and FR-031 classification in `crates/proto123-csv/src/classify.rs` (using `proto123_value::parse_plain_number` and the `datetime` helpers, and the R16 prefix rule for labels), with `CsvError` per `data-model.md` `CsvError.line` and `CsvError.kind`; make T100 and T101 pass
- [X] T103 [US5] Route CSV and TSV in `files::decode` in `crates/proto123-engine/src/files.rs` (tab for `.tsv`/`.tab` ignoring case, else comma), set `Document.format` to `Csv` or `Tsv` and the proposed save name to `<base>.ods`, and report the unparsed-formula count in the load warning; add `proto123-csv` to `crates/proto123-engine/Cargo.toml`; extend `crates/proto123-engine/tests/it/files.rs`
- [X] T104 [P] [US5] Write `corpus/valid/classify.csv` and `corpus/valid/classify.tsv` covering every FR-031 rule, their `corpus/valid/classify.csv.expect` and `corpus/valid/classify.tsv.expect` in the contracts/corpus-and-xtask.md §1 format, and `corpus/hostile/unterminated.csv`, `corpus/hostile/invalid-utf8.csv`, `corpus/hostile/too-many-columns.csv` with their lines in `corpus/hostile/EXPECT`; add one `ATTRIBUTION.md` fixture-table row per file (original work, MIT OR Apache-2.0)
- [X] T105 [US5] Write the shared scenario `crates/proto123-testkit/src/scenarios/s002/us5.rs` (open `classify.csv`, check types, save, reopen, compare) and run it on both targets in `apps/proto123-wasm/tests/it/scenarios.rs` and `apps/proto123-term/tests/it/scenarios.rs`

**Checkpoint**: CSV and TSV open with typed cells and save as `.ods`; no CSV is ever written.

---

## Phase 8: User Story 6 — Damaged or hostile files never hurt the session (Priority: P2)

**Goal**: A clean-room hostile corpus built from text sources, every fixture rejected with its typed reason within 2 seconds, and the session unchanged afterwards.

**Independent Test**: `cargo test -p proto123-ods --test it hostile` and `cargo test -p proto123-engine --test panic_hunt -- --ignored` pass over `corpus/hostile/`; opening a few of the files in each target leaves the workbook unchanged (spec US6).

### Tooling for User Story 6

- [X] T106 [US6] Implement `crates/proto123-testkit/src/zipbuild.rs`: build a package from a `corpus/src/<kind>/<fixture>/` directory with every `build.txt` key (`order`, `method.<entry>`, `extra.<entry>`, `encrypt-flag.<entry>`, `truncate`, `raw-override.<entry>`) and every `gen.txt` generator (`bomb`, `deep`, `repeat-past-grid`, `cells`, `long-text`, `concat-chain`, `cfb`, `sheets`), with fixed DOS time `1980-01-01 00:00` (contracts/corpus-and-xtask.md §1); tests in `crates/proto123-testkit/tests/it/zipbuild.rs`
- [X] T107 [US6] Implement `cargo xtask corpus` and `cargo xtask corpus --check` in `xtask/src/corpus.rs` and `xtask/src/main.rs` (deterministic rebuild of every binary fixture; `--check` exits 1 naming each fixture whose committed bytes differ), adding `proto123-testkit` as a normal dependency in `xtask/Cargo.toml`; tests in `xtask/tests/it/corpus.rs`
- [X] T108 [US6] Write `corpus/src/hostile/<fixture>/` sources for every `.ods` hostile fixture in contracts/corpus-and-xtask.md §4 (`truncated`, `not-a-zip`, `mimetype-deflated`, `mimetype-second`, `mimetype-wrong`, `mimetype-extra-field`, `text-document.odt`, `encrypted`, `bomb`, `deep-xml`, `repeat-past-grid`, `too-many-cells`, `too-many-sheets` (257 empty sheets → `Limit(Sheets)`), `duplicate-sheets`, `cyclic`, `long-text`, `concat-doubling`, `bad-crc`, `doctype-entity`), build them with `cargo xtask corpus` into `corpus/hostile/`, add their lines (`ok-circ` and `ok-value` for the two that load) to `corpus/hostile/EXPECT`, and add one `ATTRIBUTION.md` row per fixture
- [X] T109 [P] [US6] Write `corpus/README.md`: layout, `build.txt` and `gen.txt` keys, `.expect` and `EXPECT` formats, how to rebuild and add a fixture, and the `ATTRIBUTION.md` requirement (FR-048)

### Tests for User Story 6 ⚠️

- [X] T110 [P] [US6] Write `crates/proto123-ods/tests/it/hostile.rs` (register in `main.rs`): load every `.ods`/`.odt` file in `corpus/hostile/` with `read_ods` and assert the `EXPECT` variant, each within 2 seconds on a thread with a deadline; `cyclic.ods` loads and shows `#CIRC!`; `concat-doubling.ods` loads and shows `#VALUE!` at the first result past 32,767 characters; empty repeats past the grid edge load with zero extra populated cells
- [X] T111 [US6] Extend `crates/proto123-engine/tests/panic_hunt.rs` (still `#[ignore]`) with a sweep that feeds every `corpus/hostile/` file and seeded mutations of every `corpus/valid/` fixture (bit flips, truncations, repeat counts set to the maximum) through `io.loaded`, asserting no panic and unchanged `CalcBook`, `UndoStack`, and `unsaved` on failure (contracts/corpus-and-xtask.md §5, AGENTS rule 30); any defect found adds its triggering input to `corpus/hostile/` (FR-049)
- [X] T112 [US6] Add an engine test in `crates/proto123-engine/tests/it/load.rs` that loads `corpus/hostile/bomb.ods`, `deep-xml.ods`, and `too-many-cells.ods` through `files::decode` with unsaved edits in the session and asserts the status names the limit and the session is unchanged

**Checkpoint**: Every hostile `.ods` and CSV fixture is rejected or loads with its stated error value, with zero aborts.

---

## Phase 9: User Story 8 — Open an `.xlsx` file from another tool (Priority: P2)
> **Scope change (2026-11-28):** `.xlsx` support was removed by operator decision. User Story 8 (`proto123-xlsx`, FR-055 to FR-059, `contracts/xlsx-import.md`) and its tasks no longer apply. Tasks T113–T125 are kept as history. The `.xlsx`, `.xlsm`, `.xlsb`, and strict OOXML refusals went with it, and `.xls` is still refused as a legacy binary workbook.


**Goal**: Import-only `.xlsx` reader with typed cells, translated formulas (including shared formulas), both date systems, left-out reporting, and rejection of unsupported package kinds.

**Independent Test**: Open each `.xlsx` fixture in `corpus/valid/`, compare with its `.expect`, change an input, check dependents recalculate, save as `.ods`, and reopen (spec US8, SC-013).

### Tests for User Story 8 ⚠️

- [X] T113 [P] [US8] Write `.xlsx`-flavour tests in `crates/proto123-formula/tests/it/xlsx.rs` (register in `main.rs`): `_xlfn.`, `_xlws.`, `_xludf.` prefixes removed; `'Jan:Mar'!B2` read as a range across sheets; `[`, `{`, a bare named expression, `A:A`, `1:1`, the space intersection operator, error literals other than the five tokens, and parse failures are untranslatable (contracts/formula-grammar.md §2)
- [X] T114 [P] [US8] Write package tests in `crates/proto123-xlsx/tests/it/package.rs`: content-type classification (main, macro-enabled, binary, strict namespaces) → `Unsupported(XlsxKind)`; relationship targets resolved relative to the source part with `../`, absolute `/`, never above the root; `TargetMode="External"` skipped and reported; a missing target → `MissingRelationship`; no workbook → `MissingPart`; shared `Budget` across parts
- [X] T115 [P] [US8] Write cell and style tests in `crates/proto123-xlsx/tests/it/cells.rs`: every `t` row of contracts/xlsx-import.md §4; missing `r` attributes follow the previous position; out-of-grid or malformed `r` → `CellReference`; duplicate position → `DuplicateCell`; shared-string index out of range → `SharedStringIndex`; runs joined and reported; `_xHHHH_` decoded; built-in and custom number-format classification per §3 including the `m` month/minute rule; 1900 serials `< 60`, `= 60` (plain number, reported), `≥ 61`; 1904 offset computed with `chrono`; error tokens without a Proto123 equivalent → `#VALUE!`; every §6 left-out trigger
- [X] T116 [P] [US8] Write formula tests in `crates/proto123-xlsx/tests/it/formulas.rs`: relative, absolute, cross-sheet, quoted-sheet, and across-sheet references in canonical form; a shared formula over a block expands to correctly shifted formulas, and a shift off the grid gives `#REF!`; a missing master, `t="array"`, and `t="dataTable"` become stored values and are counted; no `<v>` → `=#NAME?` counted; a name with no matching sheet → `#REF!`

### Implementation for User Story 8

- [X] T117 [US8] Add `Flavour::Xlsx` handling to `crates/proto123-formula/src/lexer.rs` and `crates/proto123-formula/src/parser.rs` per contracts/formula-grammar.md §2, returning a distinct untranslatable error; make T113 pass
- [X] T118 [US8] Implement `XlsxError` and `XlsxKind` in `crates/proto123-xlsx/src/error.rs` per `data-model.md` `XlsxError` and `XlsxKind`, and content types and relationships in `crates/proto123-xlsx/src/package.rs` per contracts/xlsx-import.md §1; make T114 pass
- [X] T119 [US8] Implement shared strings in `crates/proto123-xlsx/src/sst.rs` and number formats and `cellXfs` in `crates/proto123-xlsx/src/styles.rs` per contracts/xlsx-import.md §3
- [X] T120 [US8] Implement date-system conversion in `crates/proto123-xlsx/src/dates.rs` per research R14, using the `proto123_value` `chrono` helpers (no hard-coded `1462`)
- [X] T121 [US8] Implement the workbook part (sheet order, names, `date1904`, chart and dialog sheets skipped, hidden state reported, `definedNames` reported) and worksheet parts (cells, formulas, shared-formula expansion with `Formula::shifted`, left-out triggers) in `crates/proto123-xlsx/src/workbook.rs` and `crates/proto123-xlsx/src/sheet.rs`, and `read_xlsx(&[u8], &ReadLimits) -> Result<Loaded, XlsxError>` in `crates/proto123-xlsx/src/lib.rs`, enforcing `ReadLimits.sheets`, `ReadLimits.cells`, and `ReadLimits.text_chars`; make T115 and T116 pass
- [X] T122 [US8] Route `.xlsx` in `files::decode` in `crates/proto123-engine/src/files.rs`, set `Document.format = Xlsx` and the proposed save name to `<base>.ods` (FR-059), and report value-replaced formulas in the load warning; add `proto123-xlsx` to `crates/proto123-engine/Cargo.toml`; extend `crates/proto123-engine/tests/it/files.rs` with an `.xlsx` open and the FR-058 rejection messages for `legacy.xls`, `.xlsm`, `.xlsb`-type, encrypted, and strict packages
- [X] T123 [P] [US8] Write `corpus/src/valid/xlsx-basic/`, `xlsx-formulas/`, `xlsx-1904/`, `xlsx-untranslatable/` from ECMA-376 only (AGENTS rule 24), build them into `corpus/valid/` with `cargo xtask corpus`, write each `.expect`, and add one `ATTRIBUTION.md` row per fixture
- [X] T124 [P] [US8] Write `corpus/src/hostile/` sources for `xlsx-truncated`, `xlsx-encrypted`, `xlsx-macro.xlsm`, `xlsx-strict`, `xlsx-bomb`, `xlsx-no-workbook`, `xlsx-missing-sheet-part`, `xlsx-sst-out-of-range`, and `legacy.xls` (`gen.txt` `cfb plain`), build them, add their `corpus/hostile/EXPECT` lines and `ATTRIBUTION.md` rows; add `crates/proto123-xlsx/tests/it/hostile.rs` asserting each variant within 2 seconds
- [X] T125 [US8] Write the shared scenario `crates/proto123-testkit/src/scenarios/s002/us8.rs` (open `xlsx-formulas.xlsx`, change an input, check dependents, save as `.ods`, reopen) and run it on both targets in `apps/proto123-wasm/tests/it/scenarios.rs` and `apps/proto123-term/tests/it/scenarios.rs`

**Checkpoint**: `.xlsx` files open with working formulas and save as `.ods`; unsupported kinds are rejected with a message naming the kind.

---

## Phase 10: User Story 7 — Maintainers prove ODF conformance automatically (Priority: P3)

**Goal**: `cargo xtask ods-conformance` checks writer rules, provenance, valid round-trips, imports, and the hostile sweep, and fails naming the fixture and rule.

**Independent Test**: `cargo xtask ods-conformance` passes on a clean checkout; a seeded writer defect (DEFLATE `mimetype`) and a removed `ATTRIBUTION.md` row each make it exit 1 naming the rule or fixture (spec US7, quickstart §3).

### Tests for User Story 7 ⚠️

- [X] T126 [P] [US7] Write `.expect` parser tests in `crates/proto123-testkit/tests/it/expect.rs`: every line kind in contracts/corpus-and-xtask.md §1 (`sheets`, `cell … number|text|formula|typed|protected … -> …`, `warning …`), comments, quoted sheet names, and a clear error naming the line for malformed input
- [X] T127 [P] [US7] Write conformance tests in `xtask/tests/it/conformance.rs` against a temporary corpus: a writer hook that DEFLATEs `mimetype` fails with `writer: mimetype must be STORED`; a fixture without an `ATTRIBUTION.md` row fails naming it; an `ATTRIBUTION.md` row naming a missing file fails; an unlisted populated cell fails; a hostile fixture with the wrong variant fails; a loader that sleeps past 2 seconds fails as a timeout; a missing `corpus/` exits 2

### Implementation for User Story 7

- [X] T128 [US7] Implement the `.expect` parser and comparator in `crates/proto123-testkit/src/expect.rs` (compares with `CellContent::same_content` and exact displayed values, requires every populated cell to be listed); make T126 pass
- [X] T129 [P] [US7] Write `corpus/src/valid/` sources for `multi-sheet-types`, `references`, `sparse-corners`, `empty`, `unsupported-content`, and `operators` per contracts/corpus-and-xtask.md §4 (FR-047: every value type and alignment; every reference form including across-sheet; every FR-052 operator and literal; a text at exactly 32,767 characters; one §5 left-out trigger per kind plus a protected formula and a formula in a non-`of:` namespace with its cached value), build them into `corpus/valid/`, write each `.expect`, and add one `ATTRIBUTION.md` row per fixture
- [X] T130 [US7] Implement `cargo xtask ods-conformance` in `xtask/src/conformance.rs` and `xtask/src/main.rs` with the six steps of contracts/corpus-and-xtask.md §3 (freshness, provenance, writer rules via `proto123_testkit::odf` on re-saved fixtures and generated workbooks with the SC-005 size check and byte-identical double write, valid round-trip, import, hostile sweep through `files::decode` with a 2-second deadline per fixture), output format, and exit codes 0/1/2; add `proto123-engine`, `proto123-ods`, `proto123-xlsx`, `proto123-csv`, and `proto123-calc` to `xtask/Cargo.toml`; make T127 pass
- [X] T131 [US7] Add `corpus --check` and `ods-conformance` to `cargo xtask ci` in `xtask/src/main.rs` (the `.github/workflows/` change is a separate infrastructure PR, AGENTS rule 18)
- [X] T132 [US7] Run `cargo xtask wasm` and record the after-size next to the T001 baseline in `.specify/specs/002-ods-csv-multisheet-io/research.md` R22; if the gzip increase exceeds +150 KiB, add a `twiggy top` breakdown and justification there (US7 scenario 3, SC-010)

**Checkpoint**: `cargo xtask ods-conformance` prints `ods-conformance: ok (…)` and exits 0.

---

## Phase 11: Polish & Cross-Cutting Concerns

**Purpose**: Documentation required by FR-016 and the contracts, performance measurement, and the full verification run.

- [X] T133 [P] Update `docs/interaction-spec.md` §1, §3, §4.3, and §5 with the new menu tree, `Ctrl+O`/`Ctrl+S`/`Ctrl+PgUp`/`Ctrl+PgDn`/`Ctrl+Q`, the tab bar mouse contract, and the new prompts (FR-016)
- [X] T134 [P] Update `docs/feature-names.md` §4 with `Worksheet → Add, Rename, Next, Previous`, `File → New, Open, Load URL, Save, Push Server`, and factual format names (FR-016, FR-060)
- [X] T135 [P] Update `docs/parity-checklist.md` with one row per new command across Keyboard, Mouse, and Menu (`cargo xtask parity` does not exist yet, research R26)
- [X] T136 [P] Update `docs/odf-conformance.md` §3 (typed values, `=A1` of a date shows the serial), §5 (mixed-type comparison order), §7 (FR-030 limits replace "64 MiB per entry"), and §8 (strict package reading and left-out kinds)
- [X] T137 [P] Update `docs/web-integration.md` §2: `PROTO123_CONFIG` fields `initialFileUrl`, `allowCrossOriginFiles`, `onSaveOds` (no `theme`), `File → Save` (no "Save ODS" entry), and the core-decides/host-fetches loading model (contracts/wasm-bridge.md §4)
- [X] T138 [P] Update `docs/architecture.md` "Current state" (L3 codecs, `proto123-package`, effect protocol, `CalcBook`) and `docs/development.md` (C compiler needed for the native build, `cargo xtask corpus` and `ods-conformance`)
- [X] T139 Add `crates/proto123-engine/tests/it/io_perf.rs` (register in `main.rs`, `#[ignore]`): a generated workbook of 3 sheets and 100,000 populated cells, a quarter formulas, opens with recalculation in under 2 s and saves in under 2 s in release mode (SC-004); it also writes that workbook and a 3 × 10,000-cell one as `.ods` to `CARGO_TARGET_TMPDIR` and prints their paths, for the browser timings in quickstart §7; record the result and the native binary size growth against T001 in the PR description
- [X] T140 Run `cargo tree -p proto123-ods -p proto123-xlsx -p proto123-csv --target wasm32-unknown-unknown -e normal` and confirm no `wasm-bindgen`, `web-sys`, `getrandom`, or `ratatui` (quickstart §1, research R2); also run the T046 golden writer test for `wasm32-unknown-unknown` if a wasm test runner is already available, otherwise record in the PR that cross-target byte equality (FR-028) rests on the shared pure-Rust writer and the native golden test
- [X] T141 Run every applicable AGENTS.md check for the modified crates — `cargo test` and `cargo clippy --all-targets -- -D warnings` per crate, `cargo xtask layers`, `cargo xtask menu-commands`, `cargo xtask wasm`, `cargo build -p proto123-term`, `cargo xtask ods-conformance`, `cargo test -p proto123-engine --test panic_hunt -- --ignored`, `cargo xtask docker-check` (`web/` changed) — and list which ran and which did not in the PR description (AGENTS rule 34)
- [X] T142 Walk through `quickstart.md` §5 (native manual), §6 (web manual), and §7 (size and performance, including the browser SC-004 and SC-008 timings), with the DOM check, the ASCII console profile, and opening a saved file in an independent ODF-compliant suite (SC-002); record the outcome and every measured number for both targets in the PR description. A p99 over 16 ms or a time over 2 s on either target means the slice is not complete (constitution Principle I) **Done with a recorded exception:** SC-008 input-to-frame p99 went over 16 ms in some headless Chromium runs (switch up to 16.5 ms, edit up to 16.1 ms; app work about 5 ms, the rest is frame wait). Operator accepted this on 2026-11-28 pending hardware re-measurement; see `log/devlog.md` (T142 sections).

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: none. T001 runs on `main` before anything else.
- **Foundational (Phase 2)**: depends on Setup. T006 → T007 → T008 are strictly sequential (move-only commits). Blocks every story.
- **US1 (Phase 3)**: depends on Foundational. MVP.
- **US2 (Phase 4)**: depends on Foundational only; independent of US1 (sheets work without files). T069 also touches `files.rs` for span normalization after decode, so if US1 is not done yet, that call is added when T057 lands.
- **US3 (Phase 5)**: depends on US1 (it extends `files.rs`, `file_cmds.rs`, the open path, and the hosts' effect runners).
- **US4 (Phase 6)**: depends on US3 (startup loading reuses `Fetch`, `ReadFile`, URL policy, and the native poll loop).
- **US5 (Phase 7)**: depends on US1 (`files::decode`) and US3 (T082 detection routes CSV). The `read_csv` crate work (T100–T102) can start right after Foundational.
- **US6 (Phase 8)**: depends on US1 (readers) and US5 for the CSV hostile entries in `EXPECT`.
- **US8 (Phase 9)**: depends on US3 (detection) and US6 (T106–T107 corpus tooling for its fixtures). The `proto123-xlsx` crate work (T113–T121) can start right after US1's `proto123-package` tasks (T050–T054).
- **US7 (Phase 10)**: depends on US5, US6, and US8 (it checks their fixtures).
- **Polish (Phase 11)**: depends on all stories.

### Within Each Story

- Tests first; they must fail before the implementation lands.
- L0 → L1 → L2 → L3 → L4 → L5 → L6, following the layer order.
- Engine commands before menu entries (every menu leaf needs a live `CommandId`).
- The shared scenario task closes each story and runs on both targets.

### Parallel Opportunities

- Phase 1: T003 and T005 alongside T002.
- Phase 2: after T008, the test tasks T009, T013, T014, T015, T021, T024, T027, T030, T037 can be written in parallel; value (T010–T012), formula (T016–T023), and model (T025–T026) implementation run in that layer order.
- US1: T044–T049 in parallel; T060 (native fs) and T061 (web host) in parallel once T058 exists.
- US2: T063–T066 in parallel; T071 (theme) in parallel with T067–T069.
- US3: T076–T080 in parallel; T088–T089 (native) in parallel with T090 (web).
- US4: T092–T094 in parallel; T097 (web) in parallel with T098 (native).
- US5 and US8 codec crates (`proto123-csv`, `proto123-xlsx`) can be built in parallel by different contributors.
- Phase 11 doc tasks T133–T138 in parallel.

---

## Parallel Example: User Story 1

```bash
# Tests first, all in different files:
Task: "T044 ZIP tests in crates/proto123-package/tests/it/zip.rs"
Task: "T045 XML guard tests in crates/proto123-package/tests/it/xml.rs"
Task: "T046 .ods writer tests in crates/proto123-ods/tests/it/write.rs"
Task: "T047 .ods round-trip tests in crates/proto123-ods/tests/it/roundtrip.rs"
Task: "T048 engine save/open tests in crates/proto123-engine/tests/it/files.rs"
Task: "T049 ODF validator in crates/proto123-testkit/src/odf.rs"

# Then the two host adapters together, once the engine commands exist:
Task: "T060 native file adapter in apps/proto123-term/src/fs.rs"
Task: "T061 web pick/download effects in web/host.js"
```

## Parallel Example: User Story 2

```bash
Task: "T063 engine sheet tests in crates/proto123-engine/tests/it/sheets.rs"
Task: "T065 tab bar tests in crates/proto123-tui/tests/it/tabs.rs"
Task: "T066 input tests in crates/proto123-tui/tests/it/input.rs"
Task: "T071 tab glyphs and tokens in crates/proto123-theme/src/lib.rs"
```

---

## Implementation Strategy

### MVP First (User Story 1)

1. Phase 1 Setup (baseline first) and Phase 2 Foundational.
2. Phase 3 US1: save and reopen `.ods` on both targets.
3. **Stop and validate**: run the US1 Independent Test and `s002/us1` on both targets.

### Incremental Delivery

1. Setup + Foundational → multi-sheet core with no visible change.
2. US1 → persistence (MVP).
3. US2 → sheet tabs.
4. US3 → URL loading, confirmations, failure handling. All P1 stories done.
5. US4 → hosting and push.
6. US5 → CSV/TSV import.
7. US6 → hostile corpus and sweep.
8. US8 → `.xlsx` import.
9. US7 → `cargo xtask ods-conformance` over the whole corpus.
10. Polish → docs, measurements, full verification.

### Parallel Team Strategy

After Foundational: one contributor on US1 → US3 → US4 (files and hosts), one on US2 (sheets and tab bar), one on the `proto123-csv` and `proto123-xlsx` codecs (US5, US8 crate tasks), joining at US6/US7 for the corpus.

---

## Notes

- [P] tasks = different files, no dependency on an incomplete task.
- Every failure-path test compares `CalcBook`, `UndoStack`, and `unsaved` before and after (contracts/commands.md "Outcome contract").
- Every fixture gets its `ATTRIBUTION.md` row in the same task that adds it (FR-048, AGENTS rule 25).
- No `#[allow]`, no `unwrap`/`expect`/indexing in non-test code, no `unsafe` (AGENTS rule 13).
- `.github/workflows/` is not touched in this feature (AGENTS rule 18).
