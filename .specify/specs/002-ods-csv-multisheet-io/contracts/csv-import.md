# Contract: CSV / TSV Import (`proto123-csv`, read only)

RFC 4180 with the relaxations below. CSV and TSV are never written (research R1, constitution Principle IV).

## 1. Input

- Delimiter: tab when the source name ends in `.tsv` or `.tab` (ignoring case), else comma (FR-032). Content detection runs first, so a ZIP, a compound file, or a non-package file named as a package (research R18) never reaches this reader.
- Encoding: UTF-8. A leading `EF BB BF` is skipped. Invalid UTF-8 → `CsvError { line, InvalidUtf8 }`, with the line where the first bad byte is.
- Line ends: `\n` or `\r\n`. A lone `\r` is data. A final line end is optional. An empty input is one empty sheet.
- Quoting: a field that starts with `"` runs to the next `"` that is not doubled. Delimiters and line ends inside it are data. Characters after the closing quote and before the next delimiter or line end are appended as written (a relaxation, for files that put text after a quote). End of input inside a quote → `UnterminatedQuote` with the line where the field began.
- Ragged rows are allowed. Missing fields are empty cells.
- Limits: rows ≤ 1,048,576 (`TooManyRows`), fields per row ≤ 16,384 (`TooManyColumns`), field text ≤ 32,767 code points (`TextTooLong`), populated cells ≤ 1,000,000 (`TooManyCells`), input ≤ 64 MiB. Each error names its line (US6 scenario 6).

## 2. Classification (FR-031, in this order; quoting does not change it)

| # | Field | Content |
|---|---|---|
| 1 | empty | no cell |
| 2 | starts with `=` | `Formula::parse(rest, Canonical)`; a parse error → `Label` with the whole text, counted in `unparsed_csv_formulas` |
| 3 | starts with `'` | `Label` without the `'` (left-aligned) |
| 4 | `parse_plain_number` succeeds and the integer part has no leading zero (`007` stays text; `0.5` and `0` are numbers) | `Number` |
| 5 | plain number followed by `%` | `Typed(Percent, n / 100)` |
| 6 | `YYYY-MM-DD` or `YYYY-MM-DDTHH:MM[:SS[.fff]]` (also with a space instead of `T`), valid per `chrono` | `Typed(Date)` / `Typed(DateTime)` |
| 7 | `H:MM`, `HH:MM`, or `HH:MM:SS[.fff]` with minutes and seconds < 60 | `Typed(Time)` |
| 8 | `TRUE` or `FALSE` ignoring case | `Bool` |
| 9 | anything else | `Label` (left), with the R16 prefix rule so the formula bar shows `'` when needed |

Rows 4–7 trim surrounding spaces before matching. Labels keep the field text exactly.

## 3. Result

One sheet named after the source's base name (`Sheet1` if that is empty), cells at the field positions, and a `LoadReport` with `unparsed_csv_formulas`. Formulas are recalculated after load, like every other format.
