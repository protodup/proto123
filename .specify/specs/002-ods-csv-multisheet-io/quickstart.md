# Quickstart: Validate Workbook Files, Multiple Sheets, and Remote Loading (Spec 002)

A run guide that proves the slice works end to end. Contracts: [commands](contracts/commands.md), [host I/O](contracts/host-io.md), [wasm bridge](contracts/wasm-bridge.md), [native CLI](contracts/native-cli.md), [formula grammar](contracts/formula-grammar.md), [.ods mapping](contracts/ods-mapping.md), [.xlsx import](contracts/xlsx-import.md), [CSV import](contracts/csv-import.md), [corpus and xtask](contracts/corpus-and-xtask.md). Entities: [data-model.md](data-model.md).

## Prerequisites

The same as [Spec 001](../001-foundational-mvp/quickstart.md) (pinned toolchain, Trunk 0.22.2, Docker for the container check), plus a C compiler for the native target (`ring`, research R6): `build-essential` on Linux, the Xcode command-line tools on macOS, MSVC on Windows. Required for the release check (SC-002), optional otherwise: an independent ODF-compliant office suite.

## 1. Guardrails

```sh
cargo xtask layers           # expect exit 0; proto123-package (L3) registered; xtask → testkit allowed
cargo xtask menu-commands    # expect exit 0 with the File/Worksheet tree from contracts/commands.md
cargo test -p xtask          # seeded: engine → testkit normal edge rejected; Tooling → Support accepted
cargo tree -p proto123-ods -p proto123-xlsx -p proto123-csv --target wasm32-unknown-unknown -e normal \
  | grep -E 'wasm-bindgen|web-sys|getrandom|ratatui'   # expect no output (R2)
```

## 2. Core units (US2, US3, US6, US8; FR-052–FR-063)

```sh
cargo test -p proto123-value -p proto123-formula -p proto123-model -p proto123-calc -p proto123-ops
cargo test -p proto123-package -p proto123-ods -p proto123-xlsx -p proto123-csv
```

Must include exact-value tests for:
- `="a"&1` → `a1`; `=1+2&3` → `33`; `="A"="a"` → `TRUE`; `=1<"a"` → `TRUE`; `="a"<TRUE` → `TRUE`; `=50%` → `0.5`; `=-50%` → `-0.5`; `=2^50%` → `1.41421356237310`; `=NOW()` → `#NAME?`, text kept.
- `&` over 32,767: the first result past the limit is `#VALUE!`, and no text is built past the limit (a test with a counting allocator, or a length-only check).
- Cross-sheet: `='Costs 2026'!B2*2` recalculates when `B2` changes; renaming to `Costs` rewrites it to `=Costs!B2*2` with the same value; `=Missing!A1` → `#REF!` and recovers when `Missing` is added; `=SUM(Jan:Mar!B2)` adds three sheets; reversed ends print in tab order; `=Jan:Mar!B2` → `#VALUE!`; a cycle through three sheets → `#CIRC!`.
- Undo: Add sheet → undo removes it → redo restores it (same id); Rename → undo restores the name and every rewritten formula; switching sheets leaves `undo_len` unchanged.
- OpenFormula: `parse_of(print_of(e)) == e` over the canonical test corpus; `[.A1]~[.B1]` → `Unsupported`.
- ZIP: every `build.txt` deviation is rejected with its variant; a 10 GB bomb stops at 256 MiB; the writer's output for the same `SaveMeta` is byte-identical twice in a row.

## 3. Conformance (US7, FR-046–FR-048, SC-001–SC-003, SC-005, SC-013, SC-014)

```sh
cargo xtask corpus --check   # expect exit 0 (committed fixtures match their sources)
cargo xtask ods-conformance  # expect "ods-conformance: ok (…)", exit 0
```

Seeded defect (US7 scenario 2): temporarily make the writer DEFLATE `mimetype`. `ods-conformance` must exit 1 with `writer: mimetype must be STORED`. Revert. Remove one fixture row from `ATTRIBUTION.md`; it must exit 1 naming that fixture. Revert.

## 4. Engine and shared scenarios (US1–US3, US5, US8; FR-050, SC-009, SC-012)

```sh
cargo test -p proto123-engine
cargo test -p proto123-testkit
cargo test -p proto123-wasm -p proto123-term     # the same scenarios through each target's input translation
cargo test -p proto123-engine --test panic_hunt -- --ignored   # hostile corpus + mutations through io.loaded
```

The scenarios run against `FakeHost` for both `HostKind`s. Each failure path (missing file, network error, cross-origin refusal, corrupt file, failed save, failed push) asserts that `CalcBook`, `UndoStack`, and `unsaved` are unchanged.

## 5. Native terminal (manual)

```sh
cargo build -p proto123-term
cargo run -p proto123-term -- corpus/valid/multi-sheet-types.ods
```

1. Three tabs show at the bottom. `Ctrl+PgDn`/`Ctrl+PgUp` and clicking tabs switch sheets, each keeping its own cursor. Double-click a tab, rename it, and `Esc` cancels. `/WA` adds `Sheet4`. `Ctrl+Z` removes it.
2. `Ctrl+S`, `Enter`: the overwrite prompt appears only if the target is not the source. Save to `/tmp/out.ods`, open it with `Ctrl+O`, and compare.
3. `TERM=linux cargo run -p proto123-term -- --glyphs ascii`: the tab bar, markers (`<` `>`), and prompts use ASCII only. Every action above also works through the `/` menu.
4. Push: start any local HTTP receiver that accepts `PUT` and records the body (the plain `python3 -m http.server` does not accept `PUT`), then run `PROTO_TOKEN=x cargo run -p proto123-term -- --push-url http://127.0.0.1:8000/up --push-method PUT --push-token-env PROTO_TOKEN`, then `/FP`. The receiver gets the same bytes as a local save, and the token never appears on screen.
5. Edit a cell, press `Ctrl+Q`: the quit confirmation appears with `[No]` focused.

## 6. Web (manual)

```sh
trunk serve   # or: cargo xtask wasm && serve dist/
cp corpus/valid/multi-sheet-types.ods dist/   # or serve the corpus folder next to dist/
```

1. Open `http://127.0.0.1:8080/?file=/multi-sheet-types.ods`: the first frame shows the workbook (US4 scenario 1).
2. `?file=https://example.org/x.ods` with the default config: nothing is fetched (DevTools Network tab is empty) and the status says cross-origin loading is not allowed (US4 scenario 3).
3. `Ctrl+S` downloads `multi-sheet-types.ods`, and the browser's own save dialog does not open (FR-042). `Ctrl+O` opens the picker in the same keypress. Cancelling it changes nothing.
4. Define `window.PROTO123_CONFIG = { onSaveOds: async (b, n) => { window.lastPush = [b, n]; } }` in the page, then `/FP`: `window.lastPush[0]` equals the bytes of a download saved at the same time. Make it `throw new Error("denied")`: the status shows `denied`.
5. Edit a cell, then reload: the browser's leave-page prompt appears. Save, then reload: no prompt (FR-061).
6. DOM check: `document.querySelectorAll("canvas").length === 1` and the only other elements in `body` are `#live`, `#picker`, and the script (constitution gate 1).

## 7. Size and performance (SC-004, SC-008, SC-010)

```sh
cargo xtask wasm    # compare gzip size with the R22 baseline; the PR states before/after and the reason
cargo run --release -p proto123-tui --example frame_budget -- --sheets 3 --cells 10000   # sheet switch and cross-sheet edit < 16 ms
cargo test --release -p proto123-engine --test it io_perf -- --ignored   # 3 sheets, 100,000 cells in all, a quarter formulas: open+recalc < 2 s, save < 2 s
```

`io_perf` also writes the workbooks it generates (3 sheets with 100,000 cells in all, and 3 sheets × 10,000 cells) as `.ods` files to `CARGO_TARGET_TMPDIR` and prints their paths. Serve them next to the release web build and measure by hand, because constitution Principle I sets the budget for every target:

1. SC-004: `performance.now()` around `io_loaded` for the 100,000-cell file (open and recalculate < 2 s), and around the call that returns the `Download` effect for `Ctrl+S` (save < 2 s).
2. SC-008: open the 3 × 10,000-cell file and record a DevTools Performance trace of 20 sheet switches (`Ctrl+PgDn`/`Ctrl+PgUp`) and 20 edits of a cell that other sheets depend on. Input-to-frame p99 must be ≤ 16 ms for each.

A p99 over 16 ms, or a time over 2 s, on either target means the slice is not complete.
