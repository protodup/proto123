# Proto123 fixture corpus

Clean-room test fixtures for the `.ods`, `.xlsx`, and CSV/TSV readers. Every fixture here is
original work, released under MIT OR Apache-2.0, and has a row in
[`ATTRIBUTION.md`](../ATTRIBUTION.md) (FR-048).

## Layout

```text
corpus/
├── src/                          hand-written sources (reviewable text)
│   ├── valid/<fixture>/          sources of binary valid fixtures
│   └── hostile/<fixture>/        sources of binary hostile fixtures
├── valid/                        conformance fixtures and their .expect files
└── hostile/                      damaged or limit-breaking inputs, and EXPECT
```

CSV and TSV fixtures are plain text, so they are written directly in `valid/` and `hostile/`
with no `src/` entry.

A binary fixture's source directory is named after the file it builds: `src/hostile/bomb.ods/`
builds `hostile/bomb.ods`. Rebuild all of them with:

```sh
cargo xtask corpus          # rebuild every binary fixture from src/
cargo xtask corpus --check  # exit 1 and name each fixture whose committed bytes differ
```

The build is deterministic: every ZIP entry carries the fixed DOS time `1980-01-01 00:00`, and
DEFLATE runs at level 6 through `proto123-testkit::zipbuild`, the test-only builder.

## Source directory rules

A source directory holds the package parts it changes, plus optional `build.txt` and `gen.txt`.
Any part it leaves out defaults to an empty spreadsheet's part:

- `mimetype` (`application/vnd.oasis.opendocument.spreadsheet`),
- `content.xml` (one empty sheet, `Sheet1`),
- `styles.xml` and `meta.xml`,
- `META-INF/manifest.xml`, listing the parts present (generated when absent).

Files named by `raw-override` or `raw` are never entries of their own.

### `build.txt` keys

One `key = value` per line; `#` starts a comment. Keys are applied in any order.

| Key | Effect |
|---|---|
| `order = a,b,…` | Entries in this order first. Then `mimetype` (if not listed), then the rest sorted. |
| `method.<entry> = stored\|deflate` | Compression. `mimetype` defaults to stored, everything else to deflate. |
| `extra.<entry> = <hex>` | Extra field bytes in the entry's local header. |
| `encrypt-flag.<entry> = true` | Sets the encryption bit on the entry. |
| `truncate = <bytes>` | Keeps only the first `<bytes>` of the finished archive. |
| `raw-override.<entry> = <file>` | Stores `<file>`'s bytes under `<entry>`, but with the CRC of the entry's own part, so the checksum does not match. |
| `raw = <file>` | The whole output is `<file>`, byte for byte (for files that are not packages). |

### `gen.txt` generators

One generator per line. A generator replaces the entry it writes.

| Generator | Writes | Meaning |
|---|---|---|
| `bomb <entry> <bytes>` | `<entry>` | One XML comment of `<bytes>` characters: a highly compressible payload that exceeds the decompression budget. |
| `deep <entry> <depth>` | `<entry>` | `<depth>` nested elements inside the automatic styles. |
| `repeat-past-grid <sheet> <col> <count>` | `content.xml` | `<sheet>` with `<col>` empty columns, then `<count>` empty columns repeated past the grid edge. No populated cells. |
| `cells <count>` | `content.xml` | Sheet `Cells` with `<count>` populated number cells. |
| `long-text <chars>` | `content.xml` | Sheet `Long` with one text cell of `<chars>` characters. |
| `concat-chain <rows>` | `content.xml` | Sheet `Chain`: `A1` is `a`, and each later row `A<n>` is `A<n-1>&A<n-1>`. |
| `sheets <count>` | `content.xml` | `<count>` empty sheets, `Sheet1` onward. |
| `cfb plain\|encrypted-package` | the whole output | A minimal compound-file header with one stream, `Workbook` or `EncryptedPackage`. |

## `.expect` format (valid fixtures)

One item per line; `#` starts a comment. Every populated cell of the loaded workbook must be listed.

```text
sheets Income, 'Costs 2026', Summary
cell Income!A1 number 1.5
cell Income!B2 text right "Total"
cell Income!C2 bool TRUE
cell Income!C3 formula "=SUM(A1:A10)" -> number 55
cell Income!D4 typed date 2026-11-26
cell Income!D5 typed percent 0.25
cell Summary!A1 protected "of:=[.A1]~[.B1]" -> error #NAME?
warning left-out "comments, merged cells" protected 1 values 0 csv-unparsed 0
```

- `cell` kinds: `number`, `text left|right|center`, `bool TRUE|FALSE`, `formula` (with its
  canonical text and `-> number|text|bool|error` for the shown value), `typed date|datetime|time|percent|currency`
  (a date or date-time is its ISO 8601 text; a time or percent is its number of days or its
  ratio, and a currency is its number with no code kept), and `protected` (its `of:` source text).
- The `warning` line is optional. When it is omitted, the load must report nothing: no left-out
  content, no protected formulas, no values kept, no unparsed CSV formulas.
- `warning left-out ""` lists no left-out kinds, and its counts still apply.

## `EXPECT` format (hostile fixtures)

One line per fixture: `<file> <outcome>`, with `#` comments allowed.

- **`.ods` and `.odt`**: the outcome is the `Debug` text of the `OdsError` the reader returns,
  for example `Package(Limit(Cells))` or `DuplicateSheetName("Dup")`. The package must be
  rejected with exactly that error.
- **`ok-empty`**: the package loads with no populated cells.
- **`ok-circ`**: the package loads, and `A1` and `A2` show `#CIRC!` after recalculation.
- **`ok-value`**: the package loads, `A15` is text of 16,384 characters, and `A16` shows
  `#VALUE!`.
- **`.csv` and `.tsv`**: the outcome is the `CsvError` kind and line, for example
  `UnterminatedQuote line 2`.

Each `.ods` and `.odt` fixture has exactly one line, and each line names an existing fixture.
`crates/proto123-ods/tests/it/hostile.rs` checks the `.ods` lines, each within two seconds.

## Adding a fixture

1. For a binary fixture, create `src/<kind>/<name>.<ext>/` with the parts it changes,
   `build.txt`, and/or `gen.txt`. Use a generator when a payload is large; keep hand-written
   sources small enough to review.
2. Run `cargo xtask corpus` to write the fixture, and commit both the source and the output.
3. Add its line to `hostile/EXPECT` (or a `.expect` file for a valid fixture).
4. Add one row to `ATTRIBUTION.md`'s fixture table.
5. Run `cargo xtask corpus --check`, then `cargo test -p proto123-ods --test it hostile`.

Name a fixture for the damage it does, not for the code it fixes, so `EXPECT` reads on its own.
