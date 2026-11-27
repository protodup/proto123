# Contract: `.xlsx` Import (`proto123-xlsx`, read only)

Written from ECMA-376 / ISO/IEC 29500 (transitional) Parts 1 and 2 only (AGENTS rule 24). Proto123 never writes this format (FR-058). Decisions: research R13–R15, R18–R20.

## 1. Package and parts

1. `Package::open` with the shared `ReadLimits` and one `Budget` for every part read (FR-057).
2. `[Content_Types].xml` gives the main part's content type. `…spreadsheetml.sheet.main+xml` → continue. `…sheet.macroEnabled.main+xml` → `Unsupported(MacroEnabled)`. `…sheet.binary.macroEnabled.main` → `Unsupported(Binary)`. Strict namespaces (`http://purl.oclc.org/ooxml/…`) in the content types or the workbook → `Unsupported(Strict)`.
3. `_rels/.rels` → the `officeDocument` relationship target (the workbook part). `xl/_rels/workbook.xml.rels` (the rels part next to the workbook) → targets for sheets, `sharedStrings`, and `styles`. Targets resolve relative to the source part's folder (`../` allowed, never above the root; a leading `/` is absolute). `TargetMode="External"` is skipped and reported (other sheet content). A target that names a missing part → `MissingRelationship(target)`. A missing workbook part → `MissingPart`.
4. Parts read: workbook, shared strings (optional), styles (optional), and each worksheet part in `<sheets>` order.

## 2. Workbook

- `<workbookPr date1904="1|true">` selects the 1904 system (R14).
- `<sheet name r:id state>`: the relationship type `…/worksheet` is loaded. `…/chartsheet` and `…/dialogsheet` are skipped and reported ("chart or dialog sheets"). `state="hidden|veryHidden"` loads normally and reports "hidden rows, columns, or sheets". Duplicate names ignoring case → `DuplicateSheetName`. More than 256 → `Limit(Sheets)`.
- `<definedNames>` with children → "named ranges".

## 3. Shared strings and styles

- `sst/si`: the text of `t`, or the concatenation of every `r/t` (runs → reported "rich text formatting"). `rPh` (phonetic) is skipped. `_xHHHH_` escapes are decoded. Each string ≤ 32,767 code points (`Limit(TextLength)`).
- `styles.xml`: `numFmts/numFmt (numFmtId, formatCode)` and `cellXfs/xf (numFmtId)`. A cell's `s` attribute indexes `cellXfs`. An out-of-range index → `BadValue`.
- Number-format classification (spec Assumptions): built-in ids 14–22, 27–36, 45–47, 50–58 → date/time (14–17, 27–36, 50–58 → Date; 22 → DateTime; 18–21, 45–47 → Time); 9 and 10 → Percent; 0 and 1 → plain. A custom code, ignoring quoted text, `\x` escapes, and `[...]` sections except elapsed-time `[h]`, `[m]`, `[s]`: `y`, `d`, or a month `m` → Date (DateTime if it also has `h` or `s`); only `h`/`m`/`s` and `[h]`/`[m]`/`[s]` → Time; `%` → Percent; anything else → plain number, with "number formats" reported when the format is not General. `m` is a minute when it follows `h` or comes before `s`, else a month.

## 4. Cells

`<row r>`/`<c r t s>`. When `r` is missing it is the next position (rows: previous + 1; cells: previous column + 1). An `r` outside the grid on a non-empty cell, or malformed → `CellReference`. Two cells at the same position → `DuplicateCell`. Populated cells over 1,000,000 → `Limit(Cells)`.

| `t` | `<v>` | Content |
|---|---|---|
| absent / `n` | number | `Number`, or `Typed` by the style's classification |
| `s` | index into shared strings | `Label` (out of range → `SharedStringIndex`) |
| `inlineStr` | – (`<is>`) | `Label` |
| `str` | text (formula result) | `Label` when there is no `<f>`, else used as the stored result |
| `b` | `0`/`1` | `Bool` |
| `e` | error token | formula `=#DIV/0!` etc.; unknown tokens → `=#VALUE!` (R13) |
| `d` | ISO 8601 | `Typed(Date/DateTime)` |

- Numbers use `str::parse::<f64>`. A non-finite or malformed number → `BadValue`.
- Date serials are converted with R14. A value outside `chrono`'s range loads as a plain Number and reports "number formats".
- Labels from files are left-aligned (alignment from `.xlsx` styles is "cell formatting", reported).

## 5. Formulas (FR-056)

- `<f>` (no `t` or `t="normal"`): parse with `Flavour::Xlsx`. Success → `Formula`. Untranslatable → the stored `<v>` typed per §4 as a plain value, counted in `formulas_as_values`. No `<v>` → `=#NAME?`, counted.
- `t="shared" ref=… si=n` with text: the master. Later cells with `t="shared" si=n` and no text get the master's AST shifted by `(dcol, drow)` from the master (`Formula::shifted`). A shift that leaves the grid gives `#REF!`, as Copy does. A missing master → counted as a value.
- `t="array"` and `t="dataTable"`: untranslatable (stored value, counted).
- A formula's sheet names are kept as written and resolve after all sheets are loaded. A name with no matching sheet → `#REF!` (FR-003).

## 6. Left-out content (FR-022)

`mergeCells` → merged cells. `cols/col` widths → column widths. `hyperlinks`, `dataValidations`, `conditionalFormatting`, `sheetProtection`, `autoFilter`, `tableParts` → other sheet content. `drawing` and `legacyDrawing` relationships → drawings and charts; comment relationships → comments. Rows or columns with `hidden="1"` → hidden rows, columns, or sheets; `customHeight="1"` → row heights; a style with fonts, fills, or borders other than index 0 → cell formatting.

## 7. Encrypted and legacy files

Detected before the package is opened (R18): the compound-file signature → `Unsupported(Encrypted)` when the UTF-16LE text `EncryptedPackage` occurs, else `Unsupported(LegacyBinary)`. The message names the kind and says it is not supported (FR-058).
