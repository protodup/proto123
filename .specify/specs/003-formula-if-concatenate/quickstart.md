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

Expected: `conditional-text.ods` passes. After a save, its `content.xml` holds `of:=FALSE()` (not `of:=FALSE`) and the `IF`/`CONCATENATE` formulas as `of:=IF(…;…;…)`.

## 4. Reference workbook (SC-001, SC-002, SC-005), manual

Run on a release build, before and after the change:

```sh
cargo build --release -p proto123-term
time ./target/release/proto123-term /path/to/budget.ods   # quit at once; compare the load time with the baseline (~50 ms)
```

Expected:
- At most 12 cells show `#NAME?`, all of them `CONCATENATE` cells that call the macro sheet-name function.
- The other recalculated values match the cached values in the file, apart from `FALSE()` shown as FALSE where the file caches `0`.
- The load time is at most 2× the baseline.

A short engine-level test helper can count the `#NAME?` cells and compare cached values, if you'd rather not inspect by hand. Keep it outside the repository, because the workbook is not redistributable.

## 5. Both targets and layers (FR-011)

```sh
cargo xtask layers
cargo xtask wasm                  # wasm build + size report; expected change < 1 KiB gzip
cargo build -p proto123-term
cargo test -p proto123-engine --test panic_hunt -- --ignored
```

Expected: all pass with no new layer edges. In the terminal, typing `=IF(A1>5;"big")` in a cell shows FALSE while A1 ≤ 5, and typing `=FALSE()` shows FALSE (not `#NAME?`).
