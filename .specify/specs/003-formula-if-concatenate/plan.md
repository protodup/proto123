# Implementation Plan: Conditional and Text-Joining Functions (IF, CONCATENATE, FALSE)

**Branch**: `003-formula-if-concatenate` | **Date**: 2026-11-29 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `.specify/specs/003-formula-if-concatenate/spec.md`

## Summary

Add `IF` and `CONCATENATE` to the evaluator in `proto123-formula` (`eval.rs`, `call`). `IF` takes 2 or 3 arguments, converts its condition to a logical value, and evaluates only the chosen branch. `CONCATENATE` is a left fold of the existing `&` operator, so the two give the same result by construction. Dependencies need no change. `Formula::references()` already collects every call argument, so both `IF` branches are precedents. `proto123-calc` already gives `#CIRC!` to every formula on a cycle or downstream of one, without evaluating it (research R4).

Planning found two gaps in the existing `TRUE()`/`FALSE()` support, and both are in scope for US3 and FR-009:
1. The canonical parser (typed entry, formula bar, CSV `=` fields) reads `FALSE()` as an unknown call, so it shows `#NAME?`. Only the `.ods` reader turned it into the constant (R5).
2. The `.ods` writer prints logicals as bare `TRUE`/`FALSE`. OpenFormula has no logical literal, and a bare identifier is a named expression, so the writer must print `TRUE()`/`FALSE()` (R6).

## Technical Context

**Language/Version**: Rust, workspace stable toolchain (edition and `rust-version` from the workspace)

**Primary Dependencies**: None added. `proto123-formula` keeps depending only on `proto123-coord` and `proto123-value`.

**Storage**: `.ods` files through `proto123-ods`. The only change is how `print_of` writes logical values in `table:formula`.

**Testing**: `cargo test`. Formula unit/integration tests go in `crates/proto123-formula/tests/it/` (`eval.rs`, `parse.rs`, `openformula.rs`). Recalculation and cycle checks go in the `proto123-calc` test binary. One new clean-room corpus fixture with an `.expect` file is checked by `cargo xtask ods-conformance`.

**Target Platform**: `wasm32-unknown-unknown` (browser) and native Linux/macOS/Windows. The change is entirely in L1, so both targets get it unchanged.

**Project Type**: Library change in the shared core (L1 formula language). No UI or command changes. Headless use (FR-011) is covered by the crate and engine test binaries; `proto123-cli` does not exist yet.

**Performance Goals**: SC-005. Loading and recalculating the reference workbook (1,850 formulas) stays within 2× of today's ~50 ms release load, measured by the same out-of-repository release-mode timing helper before and after (quickstart.md §4: `proto123_engine::files::decode` + `proto123_calc::CalcBook::from_workbook`, median of 10 runs). `IF` does less work than an aggregate, and `CONCATENATE` costs the same as a chain of `&`, so no measurable change is expected.

**Constraints**: No panics on any input (AGENTS.md rule 13). Recursion stays bounded by the parser's nesting cap (`MAX_DEPTH` = 256). No new dependency. The wasm size change is measured by `cargo xtask wasm` and is expected to be under 1 KiB gzip.

**Scale/Scope**: Two functions, one parser rule, and one printer rule, in about 4 source files. One corpus fixture. Docs updated: `docs/odf-conformance.md` §5.3 (functions and known differences) and §5.1 (logical constants written as `TRUE()`/`FALSE()`, read in both forms). The finished Spec 002 contract is not edited; this spec's contract §3 extends its OpenFormula mapping.

No item needs clarification. Research R1–R8 records each decision.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

| # | Gate | Status |
|---|------|--------|
| 1 | No per-cell DOM (Principle I) | Pass. No rendering change. |
| 2 | Keyboard + mouse for every new interaction (III) | Pass. There is no new interaction. Formulas are entered through the existing edit flow. |
| 3 | Logic stays in the shared Rust core (II) | Pass. All changes are in L1 `proto123-formula`. Nothing changes in `web/`, `proto123-wasm`, or `proto123-term`. |
| 4 | Same behavior on web and native (II) | Pass. A single implementation in the shared crate (FR-011). |
| 5 | `.ods` output stays ODF-compliant with OpenFormula syntax (IV) | Pass, and conformance improves. Logicals are now written as `TRUE()`/`FALSE()` (R6). `IF`/`CONCATENATE` already print as `NAME(a;b)`. The round-trip is checked by a new corpus fixture (SC-004). |
| 6 | 16 ms budget and wasm size measured (I) | Pass. Per-cell work is the same as or less than existing functions. `cargo xtask wasm` reports the size. |
| 7 | Minimal-terminal profile (V) | Pass. No UI change. |
| — | DAG recalculation and cycle detection tested (VI) | Pass. Tests cover branch-only precedents and `#CIRC!` through a branch that is not taken (R4). |
| — | No silent failures (AGENTS.md rule 15) | Pass. A wrong argument count, a range argument, or a text condition gives `#VALUE!`. Unknown functions stay `#NAME?`. |
| — | Trademark-safe naming (rule 23) | Pass. `IF` and `CONCATENATE` are OpenFormula standard names (`docs/feature-names.md` rule 3). |

**Post-design re-check (after Phase 1)**: All gates still pass. The design adds no crate, no layer edge, no command, and no dependency. Complexity Tracking stays empty.

## Project Structure

### Documentation (this feature)

```text
.specify/specs/003-formula-if-concatenate/
├── plan.md                       # This file
├── research.md                   # Phase 0: decisions R1–R8
├── data-model.md                 # Phase 1: values, conversions, precedents
├── quickstart.md                 # Phase 1: validation guide
├── contracts/
│   └── formula-functions.md      # Phase 1: IF, CONCATENATE, TRUE()/FALSE() contract
├── checklists/requirements.md    # From /speckit-specify
└── tasks.md                      # Phase 2 (/speckit-tasks, not created here)
```

### Source Code (repository root)

```text
crates/proto123-formula/
├── src/
│   ├── eval.rs           # call(): add IF and CONCATENATE; condition-to-logical helper
│   ├── parser.rs         # parse_call(): TRUE() / FALSE() with no arguments → Expr::Bool (R5)
│   ├── print.rs          # print_expr(): Bool prints TRUE()/FALSE() in Style::OpenFormula (R6)
│   └── openformula.rs    # translate(): drop the TRUE()/FALSE() collapse now owned by the parser (R5)
└── tests/it/
    ├── eval.rs           # acceptance scenarios and edge cases (SC-003)
    ├── parse.rs          # TRUE()/FALSE() parse to constants; canonical text
    └── openformula.rs    # Bool prints as TRUE()/FALSE(); IF/CONCATENATE round-trip

crates/proto123-calc/tests/it/   # recalculation through the branch not taken; #CIRC! via a branch (FR-008)

corpus/
├── src/valid/conditional-text.ods/content.xml   # new clean-room fixture source
└── valid/conditional-text.ods(.expect)          # built fixture + expected values

ATTRIBUTION.md                    # rows for the new fixture and its .expect (rule 25)
docs/odf-conformance.md           # §5.3: IF, CONCATENATE implemented, with differences (FR-012)
```

**Structure Decision**: The function rules belong to the L1 formula language, which owns evaluation, parsing, and OpenFormula printing. No other layer changes behavior. `proto123-calc` and `proto123-ods` get tests only. The ODS writer already calls `print_of`, so the R6 fix reaches it with no code change there.

## Complexity Tracking

No constitution violations. Nothing to justify.
