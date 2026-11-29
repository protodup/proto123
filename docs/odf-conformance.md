# Proto123 ODF 1.3 Conformance Specification

> **Standard Target:** OASIS OpenDocument Format (ODF) 1.3 / ISO/IEC 26300 (Parts 2, 3, and 4 — Packages, OpenDocument Schema, and Recalculated Formula / OpenFormula)
> **Owning Crates:** `proto123-ods` (L3), `proto123-csv` (L3, import only), `proto123-formula` (L1), `proto123-value` (L0)
> **Automated Gate:** `cargo xtask ods-conformance`

This document defines the exact structural, XML, OpenFormula, and security invariants that **Proto123** MUST uphold so every generated `.ods` file opens cleanly without repair prompts, formula loss, or semantic drift in LibreOffice Calc, Collabora, and other ODF-compliant suites.

**Output is always `.ods`.** `.csv` is accepted as input only (see Section 9); Proto123 never writes it.

---

## 1. ZIP Package Container Rules (ODF 1.3 Part 2)

Every `.ods` archive written by `proto123-ods` MUST conform strictly to the ODF ZIP container layout:

1. **Entry #0 (`mimetype`):**
   - MUST be the **first** entry in the ZIP archive.
   - MUST be stored uncompressed (`CompressionMethod::Stored`).
   - MUST NOT contain ZIP extra fields, encryption, or a trailing newline.
   - MUST contain the exact 46 ASCII bytes:
     ```text
     application/vnd.oasis.opendocument.spreadsheet
     ```
2. **Required Package Files:**
   - `content.xml` — spreadsheet tables, cell values, cached display text, and OpenFormula expressions.
   - `styles.xml` — named styles, default number/date/currency formats, and page layout definitions.
   - `meta.xml` — document metadata (generator `Proto123/<version>`, creation/modification timestamps in ISO 8601 UTC via `chrono`).
   - `META-INF/manifest.xml` — package manifest declaring `manifest:version="1.3"`, the root entry (`manifest:full-path="/"` with media type `application/vnd.oasis.opendocument.spreadsheet`), and every XML file present in the archive.
3. **Deterministic Serialization:**
   - Entry order, XML attribute order, and style IDs MUST be deterministic across native and `wasm32-unknown-unknown` builds so identical workbooks produce reproducible `.ods` output.

---

## 2. Normative XML Namespaces

`content.xml`, `styles.xml`, `meta.xml`, and `META-INF/manifest.xml` MUST declare and use standard OASIS ODF 1.3 namespace URIs:

| Prefix | Namespace URI |
|---|---|
| `office` | `urn:oasis:names:tc:opendocument:xmlns:office:1.0` |
| `table` | `urn:oasis:names:tc:opendocument:xmlns:table:1.0` |
| `text` | `urn:oasis:names:tc:opendocument:xmlns:text:1.0` |
| `style` | `urn:oasis:names:tc:opendocument:xmlns:style:1.0` |
| `fo` | `urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0` |
| `number` | `urn:oasis:names:tc:opendocument:xmlns:datastyle:1.0` |
| `meta` | `urn:oasis:names:tc:opendocument:xmlns:meta:1.0` |
| `dc` | `http://purl.org/dc/elements/1.1/` |
| `of` | `urn:oasis:names:tc:opendocument:xmlns:of:1.2` |
| `manifest` | `urn:oasis:names:tc:opendocument:xmlns:manifest:1.0` |

Root elements MUST carry `office:version="1.3"`.

---

## 3. Cell Value Types & Mapping (`proto123-value` <-> ODF XML)

Every populated `<table:table-cell>` MUST carry both the machine-readable ODF value attributes and the cached display representation inside `<text:p>` so viewers that do not recalculate on open render the exact evaluated result:

| Internal `CellValue` | `office:value-type` | Machine Value Attribute(s) | Cached Display (`<text:p>`) |
|---|---|---|---|
| `Number(f64)` | `float` | `office:value="<ieee-decimal>"` | Formatted numeric string |
| `Currency(f64, code)` | `currency` | `office:value="<decimal>"`, `office:currency="USD"` (the code is kept when it is three ASCII letters; any other code is left out and reported, FR-022) | Formatted currency string |
| `Percentage(f64)` | `percentage` | `office:value="<ratio>"` (e.g., `0.25`) | Formatted percent (e.g., `25%`) |
| `Date(NaiveDate)` | `date` | `office:date-value="YYYY-MM-DD"` | Formatted date string |
| `DateTime(NaiveDateTime)` | `date` | `office:date-value="YYYY-MM-DDTHH:MM:SS"` | Formatted date-time string |
| `Duration` / `Time` | `time` | `office:time-value="PT...S"` (ISO 8601 duration) | Formatted duration string |
| `Bool(bool)` | `boolean` | `office:boolean-value="true"` or `"false"` | `TRUE` / `FALSE` |
| `Text(String)` | `string` | *(optional `office:string-value` on formulas)* | Escaped `<text:p>` lines |
| `Error(CalcError)` | `string` | `office:string-value="#DIV/0!"` (etc.) | Error literal (`#DIV/0!`, `#REF!`, etc.) |
| `Empty` | *(omitted)* | *(omitted)* | *(omitted)* |

- Non-finite IEEE-754 numbers (`NaN`, `±Inf`) MUST NEVER be serialized as raw `office:value="NaN"` or `"inf"`; they MUST evaluate to `#NUM!` or `#DIV/0!` before serialization.
- Date/time conversions MUST use `chrono`—never hand-rolled calendar arithmetic.
- **Typed values in formulas.** Dates are day serial numbers counted from the ODF null date `1899-12-30`; times are fractions of a day (`12:00:00` is `0.5`). A typed value keeps its type through a plain reference: `=A1` of a date cell is still a date and shows its short form (for example `26-Nov-26`), and `=A1+1` adds one day to the serial.
- **Typed cells keep their type on save.** Percentages keep their ratio (`0.25` is written as `25%`), and a currency keeps its code.

---

## 4. Sparse Sheet Compression

Because `proto123-model` uses sparse storage:

- Consecutive identical empty cells MUST be collapsed using `table:number-columns-repeated`.
- Consecutive empty rows MUST be collapsed using `table:number-rows-repeated`.
- Trailing empty cells in a row and trailing empty rows in a sheet MUST NOT be emitted unnecessarily.
- On **read**, `proto123-ods` MUST ignore excessive trailing empty repetition counts (e.g., `table:number-columns-repeated="16384"` or `table:number-rows-repeated="1048576"` emitted by external suites for default formatting) without allocating memory for empty cells.

---

## 5. OpenFormula (`of:=...`) Conformance (ODF 1.3 Part 4)

### 5.1 Reference & Expression Syntax
- All formula cells MUST store formulas in `table:formula` prefixed with `of:=` (e.g., `table:formula="of:=SUM([.A1:.A10])"`).
- **Same-sheet cell reference:** `[.A1]`, absolute `[$A$1]` or `[.$A$1]`.
- **Same-sheet range reference:** `[.A1:.C10]`.
- **Cross-sheet reference:** `[Sheet2.B4]` or `['Budget 2026'.B4]` (single-quoted when the sheet name contains spaces or special characters, with internal `'` doubled as `''`).
- **String literals** inside OpenFormula use double quotes (`"text"`), with embedded `"` escaped as `""`.
- **Logical constants.** OpenFormula has no logical literal, and a bare name is a named expression, so `TRUE` and `FALSE` are written as `of:=TRUE()` and `of:=FALSE()`. Both forms (`TRUE()` and bare `TRUE`) are read as the constants.
- **Protected formulas (FR-054).** An `of:` formula that uses syntax outside the language (the union `~` and intersection operators, inline arrays, named expressions, external references) is kept as its original text, is saved back unchanged, and shows `#NAME?` until the syntax is supported. Formulas in another namespace, and `of:` text that is not valid OpenFormula, load as their cached value and are counted in the load warning.

### 5.4 Comparison Order for Mixed Types
Comparisons (`=`, `<>`, `<`, `<=`, `>`, `>=`) between values of different types follow one fixed order: **Number < Text < Boolean** (`formula-grammar.md`). Two numbers compare by value. Two texts compare ignoring case. Two Booleans compare with `FALSE < TRUE`. An empty cell is `0` against a number and `""` against text, and two empty cells are equal. So `="a">1` is `TRUE` and `=TRUE>"z"` is `FALSE`.

### 5.2 Error Literals
Error values follow OASIS OpenFormula conventions and MUST propagate cleanly without panics or silent fallback to `0`:

| Literal | Meaning |
|---|---|
| `#DIV/0!` | Division by zero |
| `#VALUE!` | Wrong operand or argument type |
| `#REF!` | Invalid, deleted, or out-of-bounds cell/sheet reference |
| `#NAME?` | Unrecognized function name or identifier |
| `#NUM!` | Invalid numeric domain (e.g., `SQRT(-1)`, overflow) |
| `#N/A` | Value not available (lookup miss or explicit `NA()`) |
| `#CIRC!` | Circular dependency detected by `proto123-calc` DAG |
| `#ERR` | General parser or syntax error |

### 5.3 Function Coverage Tiers
- **Tier 1 (Phase 1 MVP):** Arithmetic (`+`, `-`, `*`, `/`, `^`, unary `-`, `%`), comparisons (`=`, `<>`, `<`, `<=`, `>`, `>=`), concatenation (`&`), `SUM`, `AVERAGE`, `MIN`, `MAX`, `COUNT`, `COUNTA`, `IF`, `AND`, `OR`, `NOT`, `ABS`, `ROUND`, `INT`, `SQRT`, `MOD`. Implemented so far: the operators, `SUM`, `AVERAGE`, `MIN`, `MAX`, `COUNT`, and `IF`.
- **Tier 2 (Phase 3–4 Core Office Parity):** `SUMIF`, `COUNTIF`, `IFERROR`, `ISBLANK`, `ISNUMBER`, `ISTEXT`, `VLOOKUP`, `HLOOKUP`, `INDEX`, `MATCH`, `LEFT`, `RIGHT`, `MID`, `LEN`, `TRIM`, `UPPER`, `LOWER`, `CONCATENATE`, `DATE`, `YEAR`, `MONTH`, `DAY`, `TODAY`, `NOW`, `NPV`, `PMT`, `FV`, `PV`. Implemented so far: `CONCATENATE`, which is the same as chaining `&`.
- **`IF` differences from OpenFormula.** Only the taken branch is evaluated. These cases differ from OpenFormula and are reported as stated:
  - `IF(condition)` with one argument is `#VALUE!`. OpenFormula returns `TRUE()` for a true condition.
  - Empty parameters such as `IF(A1;;2)` are not read. In typed entry this is a syntax error. In an `.ods` file the formula is kept as protected text and shows `#NAME?`.
  - Text as a condition is `#VALUE!`. OpenFormula leaves text-to-logical conversion implementation-defined.
  - A circular reference is found through every referenced cell, including a branch that is not taken, so `IF(TRUE();1;C1)` in `C1` is `#CIRC!`.
- **Unsupported Functions:** If an imported `.ods` contains a valid OpenFormula function not yet implemented in `proto123-formula`, the original formula AST/text MUST be preserved for round-trip while evaluating to an explicit `#NAME?` diagnostic (or preserving the cached value only in read-only inspect mode with an explicit warning—never silently claiming evaluation succeeded).

---

## 6. Round-Trip Guarantees & Unknown Metadata

When loading an existing `.ods` and saving it back:

- **Guaranteed preserved:** sheet names & order, cell coordinates, values, types, OpenFormula expressions, column widths, basic alignment & number styles, and document metadata.
- **Pass-through preservation:** unrecognized XML styles, custom namespaces, or non-tabular metadata SHOULD be retained in an opaque per-workbook/per-sheet extension bag where safe, or explicitly flagged in `proto123-cli inspect` diagnostics when dropped.

---

## 7. Hostile-Input & Safety Guards (Zero-Panic Policy)

Because `proto123-ods` runs directly on untrusted remote URLs and local user files, inside WebAssembly and in the native terminal app:

- **Read limits (FR-030, `ReadLimits`):** A file is rejected with a typed error naming the limit when it exceeds any of these defaults: input size 64 MiB; total decompressed size of the package parts read 256 MiB, counted while decompressing; XML nesting depth 128; 256 sheets; 1,000,000 populated cells per workbook; 32,767 characters per text value (FR-063). Empty repeats past the grid edge are ignored without allocation, and no input can cause an abort, unbounded recursion, or a hang.
- **XML Depth & Entity Guards:** Reject deeply nested XML (max depth 128) and refuse document type definitions and entities, so nothing external is expanded (`doctype-entity.ods` is refused as `Package(Xml(Doctype))`).
- **Coordinate Bounds:** Repeats past the grid edge are ignored, and populated cells outside the grid (`1,048,576` rows × `16,384` columns) are rejected with a typed error, never integer overflow or panic.
- **Invalid UTF-8 / Truncated ZIPs:** Always return structured `Result<Workbook, OdsError>`.

---

## 8. Conformance Verification (`cargo xtask ods-conformance`)

Every PR touching `proto123-ods`, `proto123-formula`, or `proto123-value` MUST pass `cargo xtask ods-conformance`, which verifies:

The command runs six steps in process and reports every failure as `ods-conformance: <fixture>: <rule>`. Exit 0 means every step passed, 1 means a rule failed, and 2 means `corpus/` is missing.

1. **Freshness:** every binary fixture matches a fresh build of its source in `corpus/src/` (the same check as `cargo xtask corpus --check`).
2. **Provenance (FR-048):** every fixture in `corpus/valid/` and `corpus/hostile/` has a row in `ATTRIBUTION.md`, and every row names an existing file.
3. **Writer rules (FR-023):** every valid fixture and three generated workbooks (empty, every value type, and two far-corner cells, which must stay under 20 KB) are written and checked with the ZIP and XML validator in `proto123-testkit`. `mimetype` is the first entry, `STORED`, with no extra field and the exact bytes; the four required parts are well-formed; the manifest lists exactly the other parts; each root declares `office:version="1.3"`; each formula starts with `of:=`. Writing twice gives identical bytes (FR-028).
4. **Round trip (FR-029):** each fixture with an `.expect` file loads as the file says (every populated cell, its display value, and the load warning), is saved, is read again, is recalculated, and still has the same cells. Numbers are compared bit for bit.
5. **Import (SC-011, SC-013):** `.csv` and `.tsv` fixtures are checked the same way as step 4; they are saved as `.ods` first.
6. **Hostile sweep (FR-030, SC-003):** every file in `corpus/hostile/` is loaded through the engine's detection path (`files::decode`) on its own thread with a ten-second deadline. The deadline was two seconds in the spec; an unoptimised build needs about 1.5 s on the slowest fixture, so two seconds failed on ordinary load, while a hang still runs far past ten. Its outcome must match its `EXPECT` line: a refusal names the error, and an `ok-*` line checks the loaded cells. A file that is not a ZIP package under a package name is refused before the reader runs, and is judged as the reader's `Package(NotZip)`.

`cargo xtask ci` runs `corpus --check` and `ods-conformance` after the tests. The `.github/workflows/` change that runs them in CI is a separate infrastructure PR (AGENTS rule 18).

### 8.1 Refused Files
A file that cannot be opened is refused with a status message that names the file, and the open document does not change (FR-058). The messages are the catalog's `StatusLoad*` entries:

| Content | Message (`{name}` is the file name) |
|---|---|
| Legacy binary spreadsheet (`.xls`) | `{name} is a binary workbook and cannot be opened` |
| Encrypted package | `{name} is encrypted and cannot be opened` |
| ZIP package of another type (for example a text document named `.ods`) | `{name} is not a spreadsheet` |
| Content that is not a package under a package name | `{name} is not a valid spreadsheet package` |

### 8.2 Left-Out Content Warning
When a file has content the slice does not model, the load succeeds for the supported content and shows one warning naming each kind left out, saying that saving will not include it (FR-022). The same warning counts formulas kept as protected text and formulas kept as their values. The kinds, and their triggers in `.ods` (ods-mapping §5), are:

| Kind | Trigger |
|---|---|
| number formats | a value cell whose effective style has a data style |
| cell formatting | a cell style with text, cell, or paragraph properties other than alignment |
| rich text formatting | a span, link, or note inside a cell's text |
| merged cells | a cell spanning more than one row or column |
| comments | an annotation |
| drawings and charts | shapes, frames, or drawing elements inside a table |
| hidden rows, columns, or sheets | a row or column whose visibility is not `visible`, or a hidden table |
| row heights | a row style with optimal row height turned off |
| named ranges | named expressions with children |
| other sheet content | content validations, database ranges, pivot tables, DDE links, label ranges, protected sheets, print ranges, conditional formats |
| calculation settings | a null date other than `1899-12-30` |
| currency codes | a currency that is not a three-letter code |

`.csv` adds formulas that could not be read (kept as text).

---

## 9. Import-Only Format (`.csv`)

- **`.csv` (`proto123-csv`):** Reads RFC 4180 CSV/TSV into the active or a new sheet, with delimiter and encoding guards.
- **Saving:** an imported workbook is always saved as ODF 1.3 `.ods`.