# Contract: `.ods` Package and Cell Mapping (`proto123-ods`)

Normative for `write_ods` and `read_ods`. It refines `docs/odf-conformance.md`, which is updated to match in the same change. Namespaces are those in `docs/odf-conformance.md` §2. Decisions: research R2–R5, R13, R16, R17, R19, R20.

## 1. Package written (FR-023, FR-028)

| # | Entry | Method | Content |
|---|---|---|---|
| 0 | `mimetype` | STORED, no extra field | `application/vnd.oasis.opendocument.spreadsheet` (46 bytes, no newline) |
| 1 | `META-INF/manifest.xml` | DEFLATE | `manifest:version="1.3"`; `/` with the spreadsheet media type and `manifest:version="1.3"`; `content.xml`, `styles.xml`, `meta.xml` as `text/xml`. Nothing else |
| 2 | `meta.xml` | DEFLATE | `meta:generator` = `Proto123/<CARGO_PKG_VERSION>`; `dc:date` = save time `YYYY-MM-DDTHH:MM:SSZ`; `meta:creation-date` = kept value, else the save time |
| 3 | `styles.xml` | DEFLATE | `office:document-styles office:version="1.3"`: empty `office:styles`, one page layout `pm1` in `office:automatic-styles`, one master page `Default` in `office:master-styles` |
| 4 | `content.xml` | DEFLATE | see §2 |

The ZIP has no data descriptors, comments, or extra fields. DOS time is the save time (UTC). Every root element carries `office:version="1.3"`. XML starts with `<?xml version="1.0" encoding="UTF-8"?>` and uses `\n` line ends. Attribute order is fixed as written in this contract. Sheets, rows, and cells are written in sorted order; no `HashMap` iteration order reaches the output (FR-028).

## 2. `content.xml`

```xml
<office:document-content …namespaces… office:version="1.3">
  <office:automatic-styles>
    <style:style style:name="co1" style:family="table-column"><style:table-column-properties style:column-width="0.889in"/></style:style>   <!-- one per distinct ColWidth, in first-use order -->
    <style:style style:name="ta1" style:family="table" style:master-page-name="Default"/>
    <style:style style:name="ceR" style:family="table-cell"><style:paragraph-properties fo:text-align="end"/></style:style>      <!-- only if used -->
    <style:style style:name="ceC" style:family="table-cell"><style:paragraph-properties fo:text-align="center"/></style:style>   <!-- only if used -->
  </office:automatic-styles>
  <office:body><office:spreadsheet>
    <table:table table:name="Income" table:style-name="ta1">
      <table:table-column …/>   <!-- runs from ColumnRuns; gaps as plain repeated columns; at least one element -->
      <table:table-row>…cells…</table:table-row>
      <table:table-row table:number-rows-repeated="41"><table:table-cell/></table:table-row>   <!-- gap of empty rows -->
    </table:table>
  </office:spreadsheet></office:body>
</office:document-content>
```

- Rows run from row 1 to the last populated row. A gap of empty rows is one repeated empty row. Within a row, a gap of empty cells is one `<table:table-cell table:number-columns-repeated="n"/>` (`n` > 1), or `<table:table-cell/>` for one cell. Nothing is written after the last populated cell or row (FR-025). An empty sheet is one column element plus one row with one empty cell.
- Column elements: written up to the last column covered by a populated cell or a `ColumnRun`.

### Cell write mapping (FR-024)

| Content | Attributes | `<text:p>` |
|---|---|---|
| `Number(n)` | `office:value-type="float" office:value="N"` | `format_full(n)` |
| `Typed(Percent)` | `percentage`, `office:value` (ratio) | grid display text |
| `Typed(Currency(c))` | `currency`, `office:value`, `office:currency="EUR"` (when present) | grid display text |
| `Typed(Date)` | `date`, `office:date-value="2026-11-26"` | grid display text |
| `Typed(DateTime)` | `date`, `office:date-value="2026-11-26T14:30:00"` (fractional seconds only if non-zero, to µs) | grid display text |
| `Typed(Time)` | `time`, `office:time-value="PT12H30M00S"` (`-PT…` for negative; seconds with up to 6 decimals) | grid display text |
| `Bool(b)` | `boolean`, `office:boolean-value="true\|false"` | `TRUE`/`FALSE` |
| `Label` | `string`, `table:style-name="ceR\|ceC"` for right/center | the text, split into `<text:p>` on `\n`, with `<text:tab/>` and `<text:s text:c="n"/>` (R17) |
| `Formula` | `table:formula="of:=…"` plus the cached result: Number → `float` + `office:value`; Text → `string` + `office:string-value`; Bool → `boolean`; Error → `string` + `office:string-value="#DIV/0!"` (no number); Empty → `float` `0` | display text of the result |
| `Protected` | `table:formula` = the original attribute value, verbatim (always `of:=…`, §3 rule 6); cached `string` `#NAME?` | `#NAME?` |

- `N` (number text): Rust's shortest round-trip form. `{}` when `1e-5 ≤ |n| < 1e15` or `n == 0`, else `{:e}` (for example `1e300`, `1.5e-7`). `-0` stays `-0` (SC-001 requires bit-identical numbers). Non-finite values cannot occur (Value invariant).
- Text-escaping: `&`, `<`, `>`, and in attributes `"`, `\t`, `\n`, `\r` as character references.

## 3. Read rules

1. **Package**: the input is ≤ 64 MiB; `Package::open` succeeds; the local header at offset 0 is `mimetype`, STORED, with no extra field, and its bytes are exactly the spreadsheet media type. Otherwise: `MimetypeNotFirst` / `MimetypeCompressed` / `MimetypeExtraField` / `MimetypeWrongBytes`, or `NotSpreadsheet { media_type }` for another ODF type.
2. **Manifest**: `META-INF/manifest.xml` must exist. Any `manifest:encryption-data` → `EncryptedPackage`. A `full-path` naming a missing part, or a missing `content.xml` entry → `ManifestMismatch(path)`. Manifest entries for parts the reader does not need are ignored, and missing optional parts (`styles.xml`, `meta.xml`, `settings.xml`, thumbnails) are allowed.
3. **Parts read**: `content.xml` (required), `styles.xml` (for named styles referenced by cells), `meta.xml` (`meta:creation-date`). All three share one decompression `Budget`.
4. **Tables**: each `table:table` in `office:spreadsheet`, in order; `table:name` is required. Duplicate names (ignoring case) → `DuplicateSheetName`. More than 256 → `Limit(Sheets)`. Rows and columns inside `table:table-header-rows`, `table:table-rows`, `table:table-row-group`, `table:table-header-columns`, `table:table-columns`, and `table:table-column-group` are read as if not grouped.
5. **Repetition**: a row or cell with `number-*-repeated = k` occupies `k` positions. Empty ones (no value type, no formula, no text) only move the position forward, even past the grid edge, with no allocation (US6 scenario 4). A non-empty repeat: first `populated + k` is checked against the cell limit (`Limit(Cells)`), then the end position against the grid (`Coordinate`), and only then are cells created. Repeated formula cells are shifted by their offset from the first copy (`Formula::shifted`), because the formula text is written for the first copy. Repeat counts above 2³² − 1 or malformed are `BadValue`.
6. **Cells**: by `office:value-type` (the reverse of §2). `table:formula` takes precedence. An `of:` prefix with a parsable body → `Formula`. An `of:` prefix whose body `parse_of` reports as `Unsupported` (FR-054 constructs) → `Protected` (counted in `protected_formulas`). Any other prefix (`oooc:`, `msoxl:`, none) or an `of:` body that `parse_of` reports as `Syntax` → the cell's cached value by its `office:value-type`, counted in `formulas_as_values`; with no usable cached value → `Error(Name)`, counted the same way. So every formula written back is OpenFormula. For cells loaded as `Formula`, cached values are ignored; the workbook is recalculated after loading. A value attribute that does not parse (a non-finite float, a bad date or duration, a duration with Y or M fields) → `BadValue { part, detail }`. Text: all `<text:p>` joined with `\n` (R17); over 32,767 code points → `Limit(TextLength)`. `table:covered-table-cell` positions are counted and skipped.
7. **Alignment**: a `string` cell's style (automatic, or named in `styles.xml`, following `style:parent-style-name` up to 8 levels) with `fo:text-align` `end`/`right` → Right, `center` → Center, `start`/`left`/`justify`/absent → Left. Then the R16 prefix rule applies.
8. **Column widths**: `table:table-column` elements with `table:style-name` resolving to `style:column-width` become `ColumnRun`s (repeats included, clipped to the grid).
9. **Meta**: `meta:creation-date` is kept verbatim if it parses as an ISO 8601 date-time; otherwise it is dropped (not an error).

## 4. Errors (all typed, none panic; FR-030)

Every `OdsError` and `PackageError` variant maps to one catalog message that names the problem, and the limit for `Limit(_)`. The hostile corpus records each fixture's expected variant name (see corpus contract).

## 5. Left-out content detection (FR-022, R19)

Reported kinds and their exact triggers (anything else is silently fine because the slice models it or it is not user content):

| Kind | Trigger |
|---|---|
| number formats | a value cell whose effective style has `style:data-style-name` |
| cell formatting | a cell's effective style has `style:text-properties`, `style:table-cell-properties` (other than `style:vertical-align` defaults), or paragraph properties other than `fo:text-align`; or a number cell has `fo:text-align` |
| rich text formatting | `text:span`, `text:a`, or `text:note` inside a cell's `text:p` |
| merged cells | `table:number-columns-spanned` or `table:number-rows-spanned` > 1 |
| comments | `office:annotation` |
| drawings and charts | `table:shapes`, `draw:frame`, or `draw:*` inside a table |
| hidden rows, columns, or sheets | `table:visibility` ≠ `visible` on rows or columns; a table style with `table:display="false"` |
| row heights | a row style with `style:use-optimal-row-height="false"` |
| named ranges | `table:named-expressions` with children |
| other sheet content | `table:content-validations`, `table:database-ranges`, `table:data-pilot-tables`, `table:dde-links`, `table:label-ranges`, `table:protected="true"`, `table:print-ranges`, `calcext:conditional-formats` |
| calculation settings | `table:null-date` with `table:date-value` ≠ `1899-12-30` |
| currency code | an `office:currency` value that is not three ASCII letters |

`settings.xml` (view settings) is never reported. Protected formulas are counted separately (FR-054).
