# Attribution & Clean-Room Provenance

> **Policy Reference:** `AGENTS.md` Rules 24–27 (Clean Room and Licences)

Every non-code asset in Proto123—including monospace web fonts served from `web/fonts/` and `.ods`/`.xlsx`/`.csv` test fixtures stored under `corpus/`—MUST be original clean-room work or carry an approved permissive open license recorded in this file in the same PR that adds it.

---

## 1. Open Standards Referenced

Proto123 implements behavior directly from public, royalty-free technical specifications:

- **OASIS OpenDocument Format (ODF) Version 1.3** (ISO/IEC 26300) — Parts 2 (Packages), 3 (OpenDocument Schema), and 4 (Recalculated Formula / OpenFormula).
- **ECMA-376 / ISO/IEC 29500 (Office Open XML)** — public specification used for `.xlsx` import only.
- **RFC 4180** — Common Format and MIME Type for Comma-Separated Values (CSV) Files.
- **ISO 8601** — Date and time string representations used in ODF `office:date-value` and `office:time-value`.
- **IEEE 754** — Double-precision floating-point arithmetic semantics.

---

## 2. Monospace Fonts (`web/fonts/`)

> **Scope:** Web target only—the native terminal app uses the terminal's own font.
>
> **Rule:** Fonts are NEVER embedded into the `.wasm` binary. Optional `.woff2` fonts are served as static files alongside `index.html` with an immediate fallback to the OS `monospace` font.

| Asset Path | Font Name & Version | Upstream Source | License | License File |
|---|---|---|---|---|
| *(none bundled yet — defaults to system `monospace`)* | — | — | — | — |

---

## 3. Test Corpus Fixtures (`corpus/`)

Every `.ods`, `.xlsx`, and `.csv` file under `corpus/valid/` and `corpus/hostile/` MUST be listed below with its creation method or upstream provenance.

### 3.1 Valid Conformance Corpus (`corpus/valid/`)

| Fixture Path | Description | Provenance / Author | License |
|---|---|---|---|
| `corpus/valid/classify.csv` | Every FR-031 classification rule, with quoting and line breaks, as one sheet | Original clean-room work by project contributors | MIT OR Apache-2.0 |
| `corpus/valid/classify.tsv` | The same records as `classify.csv`, tab-separated | Original clean-room work by project contributors | MIT OR Apache-2.0 |
| `corpus/valid/classify.csv.expect` | Expected cells and warning of `classify.csv` after load | Original clean-room work by project contributors | MIT OR Apache-2.0 |
| `corpus/valid/classify.tsv.expect` | Expected cells and warning of `classify.tsv` after load | Original clean-room work by project contributors | MIT OR Apache-2.0 |
| `corpus/valid/xlsx-basic.xlsx` | Several sheets with shared and inline strings, Booleans, an error, dates, and percentages; ECMA-376 written from the spec | Original clean-room work by project contributors | MIT OR Apache-2.0 |
| `corpus/valid/xlsx-basic.xlsx.expect` | Expected cells and warning of `xlsx-basic.xlsx` after load | Original clean-room work by project contributors | MIT OR Apache-2.0 |
| `corpus/valid/xlsx-formulas.xlsx` | Relative, absolute, cross-sheet, quoted, across-sheet, shared-block, and `_xlfn.` formulas | Original clean-room work by project contributors | MIT OR Apache-2.0 |
| `corpus/valid/xlsx-formulas.xlsx.expect` | Expected cells and values of `xlsx-formulas.xlsx` after recalculation | Original clean-room work by project contributors | MIT OR Apache-2.0 |
| `corpus/valid/xlsx-1904.xlsx` | A workbook in the 1904 date system with dates at 0, 1, and 1000 | Original clean-room work by project contributors | MIT OR Apache-2.0 |
| `corpus/valid/xlsx-1904.xlsx.expect` | Expected cells of `xlsx-1904.xlsx` after load | Original clean-room work by project contributors | MIT OR Apache-2.0 |
| `corpus/valid/xlsx-untranslatable.xlsx` | Array, structured, external, and named formulas and one with no stored value | Original clean-room work by project contributors | MIT OR Apache-2.0 |
| `corpus/valid/xlsx-untranslatable.xlsx.expect` | Expected cells and warning of `xlsx-untranslatable.xlsx` after load | Original clean-room work by project contributors | MIT OR Apache-2.0 |
| `corpus/valid/multi-sheet-types.ods` | Three sheets with every value type (number, text in each alignment, Boolean, percentage, date, date-time, time) written from the OpenDocument 1.3 specification | Original clean-room work by project contributors | MIT OR Apache-2.0 |
| `corpus/valid/multi-sheet-types.ods.expect` | Expected cells and warning of `multi-sheet-types.ods` after load | Original clean-room work by project contributors | MIT OR Apache-2.0 |
| `corpus/valid/references.ods` | Same-sheet, cross-sheet, quoted-name, absolute-sheet, and across-sheet range formulas written from the OpenFormula reference syntax | Original clean-room work by project contributors | MIT OR Apache-2.0 |
| `corpus/valid/references.ods.expect` | Expected cells and recalculated values of `references.ods` | Original clean-room work by project contributors | MIT OR Apache-2.0 |
| `corpus/valid/sparse-corners.ods` | One cell in the first position and one at the far corner `XFD1048576`, with no cells between | Original clean-room work by project contributors | MIT OR Apache-2.0 |
| `corpus/valid/sparse-corners.ods.expect` | Expected cells of `sparse-corners.ods` after load | Original clean-room work by project contributors | MIT OR Apache-2.0 |
| `corpus/valid/empty.ods` | A workbook with one sheet and no populated cells | Original clean-room work by project contributors | MIT OR Apache-2.0 |
| `corpus/valid/empty.ods.expect` | Expected result of `empty.ods` after load | Original clean-room work by project contributors | MIT OR Apache-2.0 |
| `corpus/valid/operators.ods` | Every OpenFormula operator and literal the language supports (arithmetic, text, comparison, percent, unary minus, parentheses, string escapes), written from the OpenFormula specification | Original clean-room work by project contributors | MIT OR Apache-2.0 |
| `corpus/valid/operators.ods.expect` | Expected recalculated values of `operators.ods` | Original clean-room work by project contributors | MIT OR Apache-2.0 |
| `corpus/valid/unsupported-content.ods` | One trigger for each left-out kind of ods-mapping §5, a protected formula, and a formula in another namespace with its cached value | Original clean-room work by project contributors | MIT OR Apache-2.0 |
| `corpus/valid/unsupported-content.ods.expect` | Expected result of `unsupported-content.ods`, including its load warning | Original clean-room work by project contributors | MIT OR Apache-2.0 |

### 3.2 Golden Test Outputs (`crates/proto123-ods/tests/it/golden/`)

| Fixture Path | Description | Provenance / Author | License |
|---|---|---|---|
| `crates/proto123-ods/tests/it/golden/writer.ods` | Three-sheet `.ods` package with every content kind, formulas, column widths, and a fixed save time; compared byte for byte by the writer's golden test (FR-028) | Generated by Proto123's own `.ods` writer from a fixture built in the test source; original work | Project license |

### 3.3 Hostile-Input Corpus (`corpus/hostile/`)

| Fixture Path | Triggered Guard / Regression | Provenance / Author | License |
|---|---|---|---|
| `corpus/hostile/unterminated.csv` | Unterminated quoted field; rejected at the line where it began | Original clean-room synthetic input | MIT OR Apache-2.0 |
| `corpus/hostile/invalid-utf8.csv` | Byte that is not UTF-8; rejected at its line | Original clean-room synthetic input | MIT OR Apache-2.0 |
| `corpus/hostile/too-many-columns.csv` | Row with more fields than the grid holds; rejected at its line | Original clean-room synthetic input | MIT OR Apache-2.0 |
| `corpus/hostile/truncated.ods` | Archive cut at 200 bytes; no end record, so the reader reports it truncated | Original clean-room synthetic input | MIT OR Apache-2.0 |
| `corpus/hostile/not-a-zip.ods` | Plain text under a spreadsheet name; not a ZIP package | Original clean-room synthetic input | MIT OR Apache-2.0 |
| `corpus/hostile/mimetype-deflated.ods` | `mimetype` entry DEFLATE-compressed; refused as compressed | Original clean-room synthetic input | MIT OR Apache-2.0 |
| `corpus/hostile/mimetype-second.ods` | `content.xml` written before `mimetype`; refused as not first | Original clean-room synthetic input | MIT OR Apache-2.0 |
| `corpus/hostile/mimetype-wrong.ods` | `mimetype` holds `text/plain`; refused as wrong bytes | Original clean-room synthetic input | MIT OR Apache-2.0 |
| `corpus/hostile/mimetype-extra-field.ods` | `mimetype` local header carries an extra field | Original clean-room synthetic input | MIT OR Apache-2.0 |
| `corpus/hostile/text-document.odt` | Text-document package under an `.odt` name; reported as not a spreadsheet | Original clean-room synthetic input | MIT OR Apache-2.0 |
| `corpus/hostile/encrypted.ods` | `content.xml` marked encrypted; refused as encrypted | Original clean-room synthetic input | MIT OR Apache-2.0 |
| `corpus/hostile/bomb.ods` | One highly compressible XML comment past the decompression budget | Original clean-room synthetic input | MIT OR Apache-2.0 |
| `corpus/hostile/deep-xml.ods` | Elements nested 200 deep; refused at the XML depth limit | Original clean-room synthetic input | MIT OR Apache-2.0 |
| `corpus/hostile/repeat-past-grid.ods` | Empty cell repeats past the grid edge; loads with no populated cells | Original clean-room synthetic input | MIT OR Apache-2.0 |
| `corpus/hostile/too-many-cells.ods` | One cell more than the populated-cell limit | Original clean-room synthetic input | MIT OR Apache-2.0 |
| `corpus/hostile/too-many-sheets.ods` | 257 empty sheets; refused at the sheet limit | Original clean-room synthetic input | MIT OR Apache-2.0 |
| `corpus/hostile/duplicate-sheets.ods` | Two sheets named "Dup"; refused as duplicate names | Original clean-room synthetic input | MIT OR Apache-2.0 |
| `corpus/hostile/cyclic.ods` | Two formulas that refer to each other; loads and shows #CIRC! | Original clean-room synthetic input | MIT OR Apache-2.0 |
| `corpus/hostile/long-text.ods` | One text cell of 40,000 characters; refused at the text limit | Original clean-room synthetic input | MIT OR Apache-2.0 |
| `corpus/hostile/concat-doubling.ods` | Concatenation chain past 32,767 characters; loads, row 16 shows #VALUE! | Original clean-room synthetic input | MIT OR Apache-2.0 |
| `corpus/hostile/bad-crc.ods` | `content.xml` stored with bytes that do not match its CRC-32 | Original clean-room synthetic input | MIT OR Apache-2.0 |
| `corpus/hostile/doctype-entity.ods` | Document type declaration with an entity; refused | Original clean-room synthetic input | MIT OR Apache-2.0 |
| `corpus/hostile/xlsx-truncated.xlsx` | Package cut at 200 bytes; reported as a truncated package | Original clean-room synthetic input | MIT OR Apache-2.0 |
| `corpus/hostile/xlsx-encrypted.xlsx` | Compound file with an `EncryptedPackage` stream; refused as encrypted | Original clean-room synthetic input | MIT OR Apache-2.0 |
| `corpus/hostile/xlsx-macro.xlsm` | Workbook with a macro-enabled main content type; refused by kind | Original clean-room synthetic input | MIT OR Apache-2.0 |
| `corpus/hostile/xlsx-strict.xlsx` | Workbook in the strict OOXML namespace; refused as strict | Original clean-room synthetic input | MIT OR Apache-2.0 |
| `corpus/hostile/xlsx-bomb.xlsx` | One sheet part compressed past the decompression budget | Original clean-room synthetic input | MIT OR Apache-2.0 |
| `corpus/hostile/xlsx-no-workbook.xlsx` | Root relationships with no office document; refused as a missing workbook | Original clean-room synthetic input | MIT OR Apache-2.0 |
| `corpus/hostile/xlsx-missing-sheet-part.xlsx` | Relationship to a sheet part that is not in the package | Original clean-room synthetic input | MIT OR Apache-2.0 |
| `corpus/hostile/xlsx-sst-out-of-range.xlsx` | Cell refers to shared string 9 in a one-string table | Original clean-room synthetic input | MIT OR Apache-2.0 |
| `corpus/hostile/legacy.xls` | Compound file without encryption; refused as a legacy binary workbook | Original clean-room synthetic input | MIT OR Apache-2.0 |
| `corpus/hostile/EXPECT` | Expected rejection per hostile fixture | Original clean-room work by project contributors | MIT OR Apache-2.0 |

---

## 4. Third-Party Rust Dependencies

All Rust crate dependencies are tracked in `Cargo.toml` and `Cargo.lock` and MUST satisfy the approved permissive license list in `AGENTS.md` Rule 27:

`MIT`, `Apache-2.0`, `BSD-2-Clause`, `BSD-3-Clause`, `ISC`, `Zlib`, `Unicode-3.0`, or `MPL-2.0`.

No GPL, LGPL, or AGPL dependencies or source references are permitted in this repository.

---

## 5. Entry Template for New PRs

When adding a font or test fixture, append a row to the matching table above with:
- exact repository path,
- concise description or font version,
- upstream URL (or `"Original clean-room work"`),
- exact SPDX license identifier and path to the bundled license text (if third-party).