---

description: "Task list for IF, CONCATENATE and logical constants"
---

# Tasks: Conditional and Text-Joining Functions (IF, CONCATENATE, FALSE)

**Input**: Design documents from `.specify/specs/003-formula-if-concatenate/`

**Prerequisites**: plan.md, spec.md, research.md (R1–R8), data-model.md, contracts/formula-functions.md, quickstart.md

**Tests**: Requested. SC-003 asks for every acceptance scenario and edge case as an exact-value check, and research R7 lists the test files. Write each story's tests first and confirm they fail before implementing.

**Organization**: Tasks are grouped by user story so each story can be built and checked on its own.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: The user story the task belongs to (US1, US2, US3)

## Path Conventions

- Formula language (L1): `crates/proto123-formula/src/`, tests in `crates/proto123-formula/tests/it/` (one binary, `main.rs`)
- Calculation (L2): tests only, in `crates/proto123-calc/tests/it/`
- ODS codec (L3): tests and golden file only, in `crates/proto123-ods/tests/it/`
- Corpus: source trees in `corpus/src/valid/<name>.ods/`, built files and `.expect` in `corpus/valid/`
- Formula tests use `Formula::parse` (canonical text). The canonical lexer accepts both `,` and `;` as argument separators, so contract formulas can be used as written.

---

## Phase 1: Setup (Baseline)

**Purpose**: Record the "before" numbers that SC-001 and SC-005 are measured against.

- [ ] T001 Confirm the starting point is green: run `cargo test -p proto123-formula`, `cargo test -p proto123-calc` and `cargo test -p proto123-ods` on `main`, and record any failures that already exist (AGENTS.md rule 37) in the local `log/devlog.md` (gitignored)
- [ ] T002 [P] Write the timing and counting helper from quickstart.md §4, outside the repository, and run it on the local reference workbook before any change. Record in the local `log/devlog.md`: the median release-mode decode + recalculation time over 10 runs (SC-005), the `#NAME?` count split into groups (a) unknown function, (b) unreadable syntax such as `;;`, and (c) depends only on (a)/(b) (SC-001), and the list of formulas that compare, count, average or join a `FALSE()` cell, which are the candidates for the SC-002 exemption. Keep the workbook and the helper outside the repository (spec Assumptions)

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: Make `TRUE()` / `FALSE()` parse to the logical constants in the canonical parser (research R5). The US1 and US2 tests type formulas such as `=IF(TRUE();1;1/0)` and need this rule first.

**⚠️ CRITICAL**: Finish this phase before the user-story phases.

- [ ] T003 Add failing tests in `crates/proto123-formula/tests/it/parse.rs`: `TRUE()`, `false()`, `FALSE( )` and `@FALSE()` parse to the same AST as `TRUE`/`FALSE` (`Expr::Bool`, data-model.md `Expr::Bool(bool)`). `Formula::parse("FALSE()")` prints canonical text `FALSE`. `TRUE(1)` stays `Expr::Call { name: "TRUE", .. }` (contract §1)
- [ ] T004 In `parse_call` in `crates/proto123-formula/src/parser.rs`, return `Expr::Bool(true|false)` when the upper-cased name is `TRUE` or `FALSE` and the argument list is empty (the early `Tok::RParen` return). Any other name or argument count stays `Expr::Call` (research R5)
- [ ] T005 Remove the `TRUE()`/`FALSE()` → `TRUE`/`FALSE` collapse from `translate` in `crates/proto123-formula/src/openformula.rs`, because the parser now owns that rule. Keep the bare `TRUE`/`FALSE` handling and the named-expression refusal. Confirm the existing `parse_of("TRUE()")` / `parse_of("FALSE()")` checks in `crates/proto123-formula/tests/it/openformula.rs` still pass unchanged (depends on T004)

**Checkpoint**: `cargo test -p proto123-formula` passes, and typed `=FALSE()` evaluates to `Value::Bool(false)`.

---

## Phase 3: User Story 1 - Conditional formulas calculate (Priority: P1) 🎯 MVP

**Goal**: `IF` with 2 or 3 arguments evaluates only the chosen branch, converts its condition by the data-model rules, and works inside `SUM` and through recalculation.

**Independent Test**: `cargo test -p proto123-formula` and `cargo test -p proto123-calc`. Every `IF` row of the contract §2 examples table passes as an exact value. Changing an input recalculates the `IF` cell and a `SUM` over it.

### Tests for User Story 1 ⚠️

> Write these first and confirm they fail (`IF` currently gives `#NAME?`).

- [ ] T006 [P] [US1] Add exact-value tests in `crates/proto123-formula/tests/it/eval.rs` for US1 acceptance scenarios 1–4 and every `IF` row of the contract §2 examples table, using the existing `Book` helper. Cover: 3-argument true and false branches; `""` kept as `Value::Text("")`; 2-argument false gives `Value::Bool(false)`; nested `IF` (A1=7 gives `mid`); lower-case `if(...)`; branch type kept (number, text, logical, error)
- [ ] T007 [P] [US1] Add edge-case tests in `crates/proto123-formula/tests/it/eval.rs` that implement the condition rules of data-model.md "Condition → logical": `Empty` → FALSE (`=IF(A1;1;2)` = 2), `Number`/`Typed` zero vs nonzero, `Bool`, every `Text` (`"5"`, `""`, `"TRUE"`) → `#VALUE!`, and `Error` passed on (`=IF(1/0;1;2)` = `#DIV/0!`). Also cover short-circuit (`=IF(TRUE();1;1/0)` = 1), an unknown function in a branch (`=IF(TRUE();NOSUCH();1)` gives `#NAME?`, `=IF(FALSE();NOSUCH();1)` gives 1; FR-010), the argument count from data-model.md "Argument rules" `IF` (`=IF(1)` and `=IF(1;2;3;4)` give `#VALUE!`), and the range rule from the same table: `=IF(A1:A3;1;2)` and `=IF(TRUE();A1:A3;1)` give `#VALUE!`, while `=IF(TRUE();1;A1:A3)` gives 1 because the branch not taken is not evaluated (FR-006)
- [ ] T008 [P] [US1] Add tests in `crates/proto123-calc/tests/it/recalc.rs`: (a) C1:C3 hold `IF` formulas giving 7, `""` and 4, and C4 `=SUM(C1:C3)` gives 11 (US1 scenario 5); (b) `=IF(A1<0;0;A1)` goes from 0 to 4 when A1 changes from -5 to 4 (scenario 3); (c) with `=IF(A1;B1;C1)` and A1 true, change C1 (named only in the branch not taken), then switch A1 to false: the `IF` cell and a `SUM` over it show the new C1 value. Assert recalculated values only, not the internal dirty set (rule 29; FR-008)
- [ ] T009 [P] [US1] Add tests in `crates/proto123-calc/tests/it/cycles.rs`: `=IF(TRUE();1;C1)` in C1 gives `#CIRC!`, and `=IF(TRUE();1;D1)` with D1 on a two-cell cycle gives `#CIRC!`, even though the branch is not taken (clarification 2026-11-29, research R4)

### Implementation for User Story 1

- [ ] T010 [US1] In `crates/proto123-formula/src/eval.rs`, add a condition-to-logical helper next to `scalar` that implements data-model.md "Condition → logical" (`Empty`, `Number`, `Typed`, `Bool`, `Text`, `Error` rows) and returns `Result<bool, ErrorKind>`
- [ ] T011 [US1] In `call` in `crates/proto123-formula/src/eval.rs`, handle `"IF"` before the aggregate match: apply the count rule from data-model.md "Argument rules" `IF`, evaluate the condition with `eval`, map it through the T010 helper (an error is the result), then evaluate and return only the chosen branch unchanged. With 2 arguments and a false condition, return `Value::Bool(false)` (FR-001 to FR-004, FR-006, research R1). Use slice patterns or `get`, never indexing (rule 13) (depends on T010)
- [ ] T012 [US1] Run `cargo test -p proto123-formula`, `cargo test -p proto123-calc` and `cargo clippy -p proto123-formula --all-targets -- -D warnings`. T006–T009 pass with no change to `refs.rs` or `proto123-calc` source (research R4). If T008 or T009 fails, stop and report, because R4's finding would then be wrong

**Checkpoint**: `IF` works on its own. Typing `=IF(A1>5;"big")` gives FALSE while A1 ≤ 5.

---

## Phase 4: User Story 2 - Text-joining formulas calculate (Priority: P2)

**Goal**: `CONCATENATE(a1; …; an)` gives exactly the result of `"" & a1 & … & an`.

**Independent Test**: `cargo test -p proto123-formula`. The `CONCATENATE` rows of the contract table pass, and a table of mixed arguments gives the same value as the `&` form.

### Tests for User Story 2 ⚠️

- [ ] T013 [P] [US2] Add exact-value tests in `crates/proto123-formula/tests/it/eval.rs` for US2 scenarios 1, 3 and 4 and the `CONCATENATE` rows of the contract §2 table: `Rent - 1200`; `#DIV/0!` passed on; `=CONCATENATE(5)` gives `Value::Text("5")`; an unknown function inside gives `#NAME?`; the count and range rules from data-model.md "Argument rules" `CONCATENATE` (`=CONCATENATE()` and `=CONCATENATE(A1:A3)` give `#VALUE!`)
- [ ] T014 [P] [US2] Add an equivalence test in `crates/proto123-formula/tests/it/eval.rs` (US2 scenario 2, FR-005). For a table of argument lists that mixes text, number, `Typed`, Bool, empty cell and two different errors, assert `CONCATENATE(x;y;z)` equals `""&x&y&z`. Include a case whose joined length exceeds `MAX_TEXT` (32,767 characters, data-model.md "Argument → text piece"), which gives `#VALUE!`, and one where the first error wins over a later one

### Implementation for User Story 2

- [ ] T015 [US2] In `call` in `crates/proto123-formula/src/eval.rs`, handle `"CONCATENATE"`: apply the count rule from data-model.md "Argument rules" `CONCATENATE`, then fold every argument's `eval` result left to right with `binary(BinOp::Concat, acc, value)`, starting from `Value::Text(String::new())`. No separate join or formatting code (research R3, data-model.md "Argument → text piece")
- [ ] T016 [US2] Run `cargo test -p proto123-formula` and `cargo clippy -p proto123-formula --all-targets -- -D warnings`. T013–T014 pass and the US1 tests still pass

**Checkpoint**: US1 and US2 both work on their own.

---

## Phase 5: User Story 3 - Logical constants stay correct (Priority: P3)

**Goal**: `TRUE()`/`FALSE()` evaluate and compare as before, are written as valid OpenFormula (`of:=TRUE()`, research R6), and every new function survives save → reopen → recalculate.

**Independent Test**: `cargo test -p proto123-formula`, `cargo test -p proto123-ods`, `cargo xtask corpus --check` and `cargo xtask ods-conformance`. The new fixture passes, and saved `content.xml` holds `of:=FALSE()`.

### Tests for User Story 3 ⚠️

- [ ] T017 [P] [US3] Add exact-value tests in `crates/proto123-formula/tests/it/eval.rs` for US3 scenarios 1–2 and FR-007: `=FALSE()` gives `Value::Bool(false)`, `=FALSE()+1` gives 1, and `=IF(1>2;1)=FALSE()` gives TRUE
- [ ] T018 [P] [US3] Add tests in `crates/proto123-formula/tests/it/openformula.rs`: `print_of` of `TRUE`/`FALSE` gives `TRUE()`/`FALSE()` (data-model.md "Serialization" `Bool(true)`, `Bool(false)` rows); `IF` and `CONCATENATE` print as `IF(…;…;…)` / `CONCATENATE(…;…)` with OpenFormula references; `parse_of(print_of(e)) == e` holds for `IF(A1=0;B1;"")`, `IF(A1>5;"big")`, nested `IF`, `CONCATENATE(A1;" - ";B1)`, `FALSE()` and `TRUE()+1`
- [ ] T019 [P] [US3] Update the expectation in `crates/proto123-ods/tests/it/write.rs` for the `formula("TRUE")` cell so it also asserts `table:formula="of:=TRUE()"`, and add a `formula("FALSE")` cell with `Value::Bool(false)` that asserts `table:formula="of:=FALSE()"` and `office:boolean-value="false"`. Do not loosen the existing value-type assertion

### Implementation for User Story 3

- [ ] T020 [US3] In `print_expr` in `crates/proto123-formula/src/print.rs`, print `Expr::Bool` as `TRUE()`/`FALSE()` when `style` is `Style::OpenFormula`, and keep `TRUE`/`FALSE` for `Style::Canonical` (research R6, data-model.md "Serialization")
- [ ] T021 [US3] Regenerate `crates/proto123-ods/tests/it/golden/writer.ods`, because the fixture's `D6` formula `TRUE` now writes `of:=TRUE()`. There is no regeneration command, so do it once with a throwaway test that you do not commit: add `#[test] fn regenerate_golden() { std::fs::write(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/it/golden/writer.ods"), proto123_ods::write_ods(&fixture_workbook(), &save_meta())).unwrap(); }` to `write.rs`, run `cargo test -p proto123-ods --test it regenerate_golden`, then delete the test and check that `git diff` shows only the `.ods` file changed. Then confirm the only difference in its `content.xml` is `of:=TRUE` → `of:=TRUE()`. The golden-file test stays byte-for-byte and is not weakened (rule 32) (depends on T020)
- [ ] T022 [US3] Create the clean-room fixture source `corpus/src/valid/conditional-text.ods/content.xml`, modelled on the structure of `corpus/src/valid/operators.ods/content.xml`. One sheet holds: inputs; 3-argument `IF` true and false branches; a `""` result; 2-argument `IF` giving FALSE; nested `IF`; `SUM` over a column of `IF` results; `CONCATENATE` with text, number, logical and empty-cell arguments; `of:=FALSE()` and `of:=TRUE()`; and one `CONCATENATE` that calls an unknown function, which is kept verbatim and shows `#NAME?` (research R7)
- [ ] T023 [US3] Build `corpus/valid/conditional-text.ods` with `cargo xtask corpus`, and write `corpus/valid/conditional-text.ods.expect` in the format of `corpus/valid/operators.ods.expect`, with the exact expected values from contract §2. The `formula "…"` strings are the canonical text the loader produces, not the contract's OpenFormula spelling: `,` as the argument separator, plain references, and logical constants without parentheses (for example `formula "=IF(A1=0,B1,\"\")"` and `formula "=FALSE"`, as `operators.ods.expect` has `formula "=TRUE"`). Check each string against `Formula::parse` canonical output rather than writing it by hand (depends on T022)
- [ ] T024 [P] [US3] Add rows for `corpus/valid/conditional-text.ods` and `corpus/valid/conditional-text.ods.expect` to `ATTRIBUTION.md` §3.1, using the same provenance and license wording as the existing original fixtures (rule 25)
- [ ] T025 [US3] Run `cargo test -p proto123-formula`, `cargo test -p proto123-ods`, `cargo xtask corpus --check` and `cargo xtask ods-conformance`. Every fixture passes, including `operators.ods`, whose bare `of:=TRUE` must still load (research R6), and `conditional-text.ods` round-trips with the same formula text and values (FR-009, SC-004)

**Checkpoint**: All three stories work, and saved files carry valid OpenFormula logical constants.

---

## Phase 6: Polish & Cross-Cutting Concerns

- [ ] T026 [P] Update `docs/odf-conformance.md` §5.3: mark `IF` (Tier 1) and `CONCATENATE` (Tier 2) as implemented, and list the four known differences from contract §4 (1-argument `IF`, empty parameters, text-to-logical gives `#VALUE!`, cycles found through the branch not taken). In §5.1, state that logical constants are written as `TRUE()`/`FALSE()` and read in both forms. Leave §3 (cell value types) as it is (FR-012, research R6)
- [ ] T027 Run the cross-target and architecture checks from AGENTS.md: `cargo xtask layers`, `cargo xtask menu-commands`, `cargo xtask wasm` (record the gzip size change, expected < 1 KiB), `cargo build -p proto123-term`, `cargo clippy -p proto123-calc -p proto123-ods --all-targets -- -D warnings`, and `cargo test -p proto123-engine --test panic_hunt -- --ignored` (FR-011)
- [ ] T028 Rerun the T002 helper on the reference workbook with the same build settings (quickstart.md §4). Every `#NAME?` cell falls in groups (a)–(c), with at most 12 in (a) (SC-001). There are 0 differences from the cached values apart from the exempt ones, and each exempt difference is checked to come only from reading a logical where the file cached `0` (SC-002, spec Assumptions). The median time is at most 2× the T002 median (SC-005). Record the results in the local `log/devlog.md` and in the PR description, and never commit the workbook
- [ ] T029 Run the terminal check in quickstart.md §5 by hand: in `cargo run -p proto123-term`, typing `=FALSE()` shows FALSE and `=IF(A1>5;"big")` shows FALSE while A1 ≤ 5. In the PR, report which checks ran and which did not (rule 34)

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: none. T002 needs the local reference workbook. If it is missing, record that SC-001, SC-002 and SC-005 were not measured.
- **Foundational (Phase 2)**: after Setup. Blocks every story, because the story tests type `TRUE()`/`FALSE()`.
- **US1 (Phase 3)**, **US2 (Phase 4)**, **US3 (Phase 5)**: each needs only Phase 2. They share `eval.rs`, so tasks that edit it run one at a time (see below).
- **Polish (Phase 6)**: after the stories you plan to ship. T026 can start once the US1 behavior is fixed.

### User Story Dependencies

- **US1 (P1)**: needs only Phase 2.
- **US2 (P2)**: needs only Phase 2. It does not use `IF`.
- **US3 (P3)**: needs Phase 2. T017's `IF(1>2;1)=FALSE()` and the fixture (T022–T023) need US1, and the fixture also needs US2. T018–T021 (printer and golden file) need neither.

### Within Each Story

- Tests before implementation, and they fail first.
- `eval.rs` changes: T010 → T011 → T015, which edit the same `call` function.
- `print.rs` (T020) → golden regeneration (T021).
- Fixture source (T022) → built file and `.expect` (T023) → conformance run (T025).

### Parallel Opportunities

- T002 runs alongside T001.
- US1 tests T006–T009: T006 and T007 add to the same file, so write them together or one after the other. T008 and T009 are in other files and can run in parallel with them.
- US2 tests T013–T014 share `eval.rs`, as do the US1 test tasks. Give each story its own `mod` block or section in the file to avoid conflicts.
- US3: T018 (`openformula.rs`), T019 (`write.rs`) and T020 (`print.rs`) touch different files. T024 (`ATTRIBUTION.md`) and T026 (`docs/`) are independent of all code tasks.

---

## Parallel Example: User Story 1

```bash
# Tests in different files, together:
Task: "IF exact-value and edge-case tests in crates/proto123-formula/tests/it/eval.rs"   # T006 + T007
Task: "IF recalculation tests in crates/proto123-calc/tests/it/recalc.rs"                 # T008
Task: "IF #CIRC! through the branch not taken in crates/proto123-calc/tests/it/cycles.rs" # T009
```

## Parallel Example: User Story 3

```bash
Task: "print_of TRUE()/FALSE() and IF/CONCATENATE round-trip tests in crates/proto123-formula/tests/it/openformula.rs"  # T018
Task: "of:=TRUE() assertion in crates/proto123-ods/tests/it/write.rs"                                                    # T019
Task: "ATTRIBUTION.md rows for conditional-text.ods"                                                                       # T024
```

---

## Implementation Strategy

### MVP First (User Story 1 Only)

1. Phase 1: record the baseline.
2. Phase 2: `TRUE()`/`FALSE()` parse to the constants.
3. Phase 3: `IF`. It removes 960 of the 1,043 `#NAME?` cells in the reference workbook.
4. **Stop and check**: run T012, and optionally a quick T028 count.

### Incremental Delivery

1. Setup + Foundational. Typed `=FALSE()` works.
2. US1 (`IF`). The budget workbook becomes usable.
3. US2 (`CONCATENATE`). Labels calculate, except where they call the macro sheet-name function.
4. US3. Valid `of:=TRUE()` output, the new corpus fixture and the round-trip guarantee.
5. Polish. Docs, cross-target checks, and the SC-001, SC-002 and SC-005 measurements.

One PR per story fits AGENTS.md rule 8. Phase 2 can ride with US1, because the US1 tests need it.

---

## Notes

- No new crate, dependency, command, menu entry or layer edge. `cargo xtask parity` is not needed.
- No hostile-input sweep entry, because no crash is being fixed (research R7).
- Non-test code must not panic: no `unwrap`, `expect` or unchecked indexing in `eval.rs`, `parser.rs` or `print.rs` (rule 13).
- Do not edit the finished Spec 002 contract. This spec's contract extends it.
