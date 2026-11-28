# Contract: Fixture Corpus, `cargo xtask corpus`, and `cargo xtask ods-conformance`

Extends [Spec 001's xtask contract](../../001-foundational-mvp/contracts/xtask.md). Decisions: research R21. Requirements: FR-046 to FR-049, SC-001 to SC-003, SC-013, SC-014.

## 1. Layout

```text
corpus/
├── src/                         # hand-written, reviewable sources (original work, MIT OR Apache-2.0)
│   ├── valid/<fixture>/         # package parts as files: mimetype, content.xml, … ([Content_Types].xml for .xlsx)
│   └── hostile/<fixture>/       # parts plus build.txt (deviations), or gen.txt (generated payloads)
├── valid/
│   ├── <fixture>.ods | .xlsx | .csv | .tsv
│   └── <fixture>.expect         # expected result after load and recalculation
├── hostile/
│   ├── <fixture>.<ext>
│   └── EXPECT                   # one line per fixture: "<file> <ErrorVariant>"
└── README.md                    # how to rebuild and add fixtures
```

CSV and TSV fixtures are written directly in `corpus/valid/` and `corpus/hostile/`, with no `src/` entry.

### `build.txt` keys (hostile packages)
`order = <entry>,<entry>,…` · `method.<entry> = stored|deflate` · `extra.<entry> = <hex>` · `encrypt-flag.<entry> = true` · `truncate = <bytes>` · `raw-override.<entry> = <file>` (bytes stored with a CRC that does not match).

### `gen.txt` generators (to keep the repository small)
`bomb <entry> <decompressed-bytes>` (one highly compressible XML text) · `deep <entry> <depth>` · `repeat-past-grid <sheet> <col> <count>` · `cells <count>` · `long-text <chars>` · `concat-chain <rows>` · `cfb plain|encrypted-package` (a minimal compound-file header, plus the UTF-16LE marker for `encrypted-package`) · `sheets <count>` (a package with that many empty sheets).

### `.expect` format
One item per line; `#` starts a comment.
```text
sheets Income, 'Costs 2026', Summary
cell Income!A1 number 1.5
cell Income!B2 text right "Total"
cell Income!C3 formula "=SUM(A1:A10)" -> number 55
cell Income!D4 typed date 2026-11-26
cell Summary!A1 protected "of:=[.A1]~[.B1]" -> error #NAME?
warning left-out "comments, merged cells" protected 1 values 0 csv-unparsed 0
```
`cell` lines compare with `CellContent::same_content` and exact displayed values. Every populated cell of the loaded workbook must be listed: unlisted cells fail the check. Kinds are `number`, `text left|right|center`, `bool TRUE|FALSE`, `formula`, `typed date|datetime|time|percent` (dates as ISO 8601 text, others as their number), and `protected`. The `warning` line is optional; when omitted, the load must report nothing (see `corpus/README.md`).

## 2. `cargo xtask corpus`

Rebuilds every binary fixture from `corpus/src/` with `proto123-testkit::zipbuild` (a test-only builder that can produce broken archives). The output is deterministic (fixed DOS time `1980-01-01 00:00`). Exit 0 when done. `--check` rebuilds in memory and exits 1, naming each fixture whose committed bytes differ.

## 3. `cargo xtask ods-conformance`

Runs in process. It reports `ods-conformance: <fixture>: <rule>` for every failure and exits 1 if any failed, 2 if `corpus/` is missing, and 0 with `ods-conformance: ok (<n> valid, <m> hostile, <k> writer checks)` otherwise.

1. **Freshness**: the same check as `corpus --check`.
2. **Provenance** (FR-048): every file under `corpus/valid/` and `corpus/hostile/` (except `EXPECT` and `.expect`) has a row in `ATTRIBUTION.md`'s fixture table, and every row names an existing file.
3. **Writer rules** (FR-023): for each written file, entry 0 is `mimetype`, STORED, with no extra field and the exact bytes; `content.xml`, `styles.xml`, `meta.xml`, and `META-INF/manifest.xml` are present and well-formed; the manifest lists exactly the other entries, with version `1.3` and the root media type; each root has `office:version="1.3"` and uses only the namespaces of `docs/odf-conformance.md` §2; every `table:formula` starts with `of:=`. It also checks that writing twice with the same save time gives identical bytes (FR-028). Written files come from: every valid fixture re-saved, plus generated workbooks (an empty workbook, every value type, sparse far corners with the SC-005 size check < 20 KB).
4. **Valid round-trip** (FR-029, SC-001, SC-014): `.ods` fixtures are read, compared to `.expect`, written, read again, recalculated, and compared again. Numbers are compared bit-for-bit.
5. **Import** (SC-011, SC-013): `.xlsx`, `.csv`, and `.tsv` fixtures are read, compared to `.expect`, then saved as `.ods` and put through step 4.
6. **Hostile sweep** (FR-030, SC-003): every fixture is loaded through the engine's detection path (`files::decode`), and the error variant must match `EXPECT`. Each load runs on a thread with a 10-second deadline (decided 2026-11-28; see `docs/odf-conformance.md` §8, which gives the measurements); a timeout or panic is a failure that names the fixture. Peak input to the codec is capped by `ReadLimits`, so memory beyond the limits cannot be reached without a limit error.

The validator code lives in `proto123-testkit::odf` and is reused by `proto123-ods`'s own integration tests. `xtask` depends on `proto123-testkit` as a normal dependency. `xtask layers` allows exactly this edge (Support → Tooling), and its tests cover both the allowed edge and a rejected `proto123-engine → proto123-testkit` normal edge.

## 4. Required fixtures (FR-047)

**valid/**: `multi-sheet-types.ods` (every value type, every alignment, three sheets); `references.ods` (same-sheet, cross-sheet, quoted name, absolute sheet, ranges, across-sheet ranges); `sparse-corners.ods`; `empty.ods`; `unsupported-content.ods` (one trigger per §5 kind of the ods contract, plus a protected formula and a formula in a non-`of:` namespace with its cached value); `operators.ods` (every FR-052 operator and literal, the FR-063 limit at 32,767); `classify.csv` and `classify.tsv` (every FR-031 row); `xlsx-basic.xlsx` (multiple sheets, shared and inline strings, Booleans, errors, dates, percentages); `xlsx-formulas.xlsx` (relative, absolute, cross-sheet, quoted, across-sheet, shared formulas over a block, `_xlfn.` prefix); `xlsx-1904.xlsx`; `xlsx-untranslatable.xlsx` (array, structured reference, external reference, named expression, a formula with no stored value).

**hostile/**: `truncated.ods`, `not-a-zip.ods`, `mimetype-deflated.ods`, `mimetype-second.ods`, `mimetype-wrong.ods`, `mimetype-extra-field.ods`, `text-document.odt` (renamed `.ods`), `encrypted.ods`, `bomb.ods`, `deep-xml.ods`, `repeat-past-grid.ods`, `too-many-cells.ods`, `too-many-sheets.ods`, `duplicate-sheets.ods`, `cyclic.ods` (loads; checked as `#CIRC!` and listed in `EXPECT` as `ok-circ`), `long-text.ods`, `concat-doubling.ods` (loads; `#VALUE!` at the first result past the limit, `ok-value`), `bad-crc.ods`, `doctype-entity.ods`, `unterminated.csv`, `invalid-utf8.csv`, `too-many-columns.csv`, `xlsx-truncated.xlsx`, `xlsx-encrypted.xlsx`, `xlsx-macro.xlsm`, `xlsx-strict.xlsx`, `xlsx-bomb.xlsx`, `xlsx-no-workbook.xlsx`, `xlsx-missing-sheet-part.xlsx`, `xlsx-sst-out-of-range.xlsx`, `legacy.xls`.

`ok-*` entries in `EXPECT` mark fixtures that must load and show the stated error value, rather than be rejected.

## 5. `panic_hunt` (AGENTS rule 30)

`proto123-engine/tests/panic_hunt.rs` gains a sweep that feeds every `corpus/hostile/` file, plus seeded random mutations (bit flips, truncations, and a repeat count set to the maximum) of every valid fixture, through `io.loaded`. It asserts no panic and an unchanged session on failure. It stays `#[ignore]`d and runs with `-- --ignored`, as in Spec 001.
