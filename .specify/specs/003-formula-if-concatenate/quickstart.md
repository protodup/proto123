# Quickstart: Validating IF, CONCATENATE, and Logical Constants

Expected results are in [contracts/formula-functions.md](contracts/formula-functions.md) §2. Decisions are in [research.md](research.md).

## Prerequisites

- The Rust toolchain and the `wasm32-unknown-unknown` target ([docs/development.md](../../../docs/development.md)).
- Optional, for §4: the reference household-budget workbook, kept as a local file outside the repository.

## 1. Formula language (SC-003)

```sh
cargo test -p proto123-formula
cargo clippy -p proto123-formula --all-targets -- -D warnings
```

Expected: every row of the contract's examples table passes as an exact-value test. `TRUE()`/`FALSE()` parse to the constants, `print_of` writes `TRUE()`/`FALSE()`, and `IF`/`CONCATENATE` round-trip through OpenFormula.

## 2. Recalculation and cycles (FR-008, R4)

```sh
cargo test -p proto123-calc
```

Expected: changing a cell named only in the branch not taken recalculates the `IF` cell and a `SUM` over it. An `IF` whose branch not taken reaches a cycle shows `#CIRC!`.

## 3. `.ods` conformance and round-trip (FR-009, SC-004)

```sh
cargo xtask corpus --check        # the committed conditional-text.ods matches its source
cargo xtask ods-conformance       # values match .expect; write → read → recalculate keeps text and values
cargo test -p proto123-ods
```

Expected: `conditional-text.ods` passes. A saved `content.xml` holds `of:=TRUE()`/`of:=FALSE()` (not bare `of:=TRUE`) and the `IF`/`CONCATENATE` formulas as `of:=IF(…;…;…)`. The writer test in `proto123-ods` (T019) checks these bytes; `ods-conformance` compares canonical formula text and values.

## 4. Reference workbook (SC-001, SC-002, SC-005), manual

Use one throwaway helper binary, kept outside the repository because the workbook is not redistributable. It depends on the workspace crates by path (`proto123-engine`, `proto123-calc`) and does three things:

1. **Time**: read the file bytes once, then 10 times run `proto123_engine::files::decode(name, &bytes)` followed by `proto123_calc::CalcBook::from_workbook(decoded.workbook)`, timing each run with `std::time::Instant`, and print the median. Always build it with `cargo run --release`. Don't time an interactive `proto123-term` session: the time to quit by hand swamps a ~50 ms load.
2. **Count `#NAME?`**: count the formula cells whose recalculated value is `#NAME?`, and split them into (a) calls to a function the language lacks, (b) protected formulas the language does not read (such as empty arguments `;;`), and (c) cells that only depend on (a) or (b).
3. **Compare with cached values**: for every other formula cell, compare the recalculated value with the cached value in the file, and list each difference. Mark a difference as exempt only when it comes from a logical value where the file cached `0`, either the `FALSE()` cell itself or a formula that compares, counts, averages or joins such a cell (spec Assumptions).

Run it before the change (T002) and after (T028) with the same build settings.

Expected after the change:
- `#NAME?` cells are only in groups (a)–(c), with at most 12 in (a): the `CONCATENATE` cells that call the macro sheet-name function (SC-001).
- 0 non-exempt differences from the cached values (SC-002).
- The median time is at most 2× the baseline median (SC-005).

## 5. Both targets and layers (FR-011)

```sh
cargo xtask layers
cargo xtask wasm                  # wasm build + size report; expected change < 1 KiB gzip
cargo build -p proto123-term
cargo test -p proto123-engine --test panic_hunt -- --ignored
```

Expected: all pass with no new layer edges. In the terminal, typing `=IF(A1>5;"big")` in a cell shows FALSE while A1 ≤ 5, and typing `=FALSE()` shows FALSE (not `#NAME?`).
