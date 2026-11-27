# Data Model: Workbook Files, Multiple Sheets, and Remote Loading (Spec 002)

Entities from the spec's Key Entities, placed in their owning crate. This builds on [Spec 001's data model](../001-foundational-mvp/data-model.md); only new or changed items are listed. Field types are indicative; names are the contract for tasks and tests. Decisions referenced as R*n* are in [research.md](research.md).

---

## L0 — `proto123-value`

### Value (changed)
`Empty | Number(f64) | Text(String) | Bool(bool) | Error(ErrorKind) | Typed(TypedNumber)`
- `Text` holds at most `MAX_TEXT = 32_767` Unicode code points (FR-063). Constructors that could exceed it return `Error(Value)` instead.
- `Typed` acts as its `value` in arithmetic, comparisons, and aggregates (R13).

### TypedNumber, NumKind, CurrencyCode (new)
| Type | Shape | Rule |
|---|---|---|
| `TypedNumber` | `{ kind: NumKind, value: f64 }` | `value` finite |
| `NumKind` | `Percent \| Currency(Option<CurrencyCode>) \| Date \| DateTime \| Time` | |
| `CurrencyCode` | `[u8; 3]` | three ASCII upper-case letters (ISO 4217 shape); anything else is dropped and reported (ods-mapping §5) |

Serial conventions: `Date` and `DateTime` are days since `1899-12-30` (a whole number for `Date`); `Time` is a duration in days (may be negative or ≥ 1). `Percent` stores the ratio (`25%` → `0.25`).

### Display additions (FR-034)
| Kind | Grid | Formula bar | Control-line tag |
|---|---|---|---|
| `Date` | `26-Nov-26` | `2026-11-26` | `(D)` |
| `DateTime` | its date (`26-Nov-26`) | `2026-11-26T14:30:00` | `(D)` |
| `Time` | `HH:MM:SS`, hours may exceed 23, leading `-` if negative | same | `(T)` |
| `Percent` | `format_general(value×100, width−1)` + `%` | underlying number | `(P)` |
| `Currency` | fixed 2 decimals | underlying number | `(C)` or `(C EUR)` |

Spec 001 FR-006 overflow rules apply (`#` fill when it does not fit).

### Parsing helpers moved here (shared by engine and CSV)
- `parse_plain_number(&str) -> Option<f64>` — moved unchanged from `proto123-engine::entry` (Spec 001 FR-004), so `proto123-csv` (L3) can use it. A move-only commit (AGENTS rule 8).
- `parse_iso_date`, `parse_iso_datetime`, `parse_clock_time` (`HH:MM[:SS[.fff]]`), `parse_iso_duration`, `format_iso_*` — `chrono`-based (R5).

---

## L0 — `proto123-coord` (unchanged)

The sheet part of a reference lives in `proto123-formula` (it is a name, not a coordinate).

---

## L1 — `proto123-formula`

### Expr (changed)
```
Expr = Number(f64) | Bool(bool) | Text(String) | ErrorLit(ErrorKind)
     | Ref   { sheet: Option<SheetSpan>, at: RefAddr }
     | Range { sheet: Option<SheetSpan>, start: RefAddr, end: RefAddr }
     | Unary(UnOp, Box<Expr>)            UnOp  = Neg | Plus | Percent
     | Binary(BinOp, Box<Expr>, Box<Expr>)
     | Call { name: String, args: Vec<Expr> }   // name upper-case, may contain '.', args may be empty
BinOp = Add | Sub | Mul | Div | Pow | Concat | Eq | Ne | Lt | Le | Gt | Ge
```

### SheetRef, SheetSpan (new — the spec's "Sheet Reference")
| Type | Shape | Rule |
|---|---|---|
| `SheetRef` | `{ name: String, abs: bool }` | `name` non-empty; compared ignoring case |
| `SheetSpan` | `One(SheetRef) \| Across(SheetRef, SheetRef)` | `Across` = FR-062 range across sheets |

- `Ref` with `Across` is allowed by the parser and evaluates to `#VALUE!` where one value is needed (FR-062).
- Printing (`print.rs`, canonical): `Name!A1`, `'Costs 2026'!B2`, `$Sheet2!A1`, `Jan:Mar!B2:C4` (quoting rule in R15).
- OpenFormula (`openformula.rs`): `parse_of(&str) -> Result<Expr, OfError>` with `OfError::Unsupported(Construct)` vs `OfError::Syntax`; `print_of(&Expr) -> String` (always `of:=` prefixed by the writer). Contract: [contracts/formula-grammar.md](contracts/formula-grammar.md) §4.

### Formula (changed)
`{ expr, canonical }`, as in Spec 001, plus:
- `Formula::parse(body, Flavour)` (R15).
- `Formula::sheet_names() -> impl Iterator<Item=&str>` — names used, for the graph's `name_dependents`.
- `Formula::rename_sheet(old, new) -> Option<Formula>` — `None` when the formula does not name `old`.
- `remap_move` gains the host context `{ host_is_moved_sheet: bool, moved_sheet: &str }`: references without a sheet part are redirected only when the host is the moved sheet; references naming the moved sheet are redirected from any host (FR-005).

### Evaluation (changed, FR-053)
`evaluate(expr, host: SheetId, src: &dyn CellSource) -> Value` where `CellSource` gains `resolve(name) -> Option<SheetId>`, `span(a, b) -> Option<Vec<SheetId>>` (tab order, normalized), and sheet-qualified `value` and `for_each_in_range`.
- `%` → `/100`; `&` → text forms (numbers via `format_full`, `TRUE`/`FALSE`, Empty → `""`), length checked before building; comparisons → `Bool` (numbers by value, text ignoring case, Empty as `0` or `""`, mixed types Number < Text < Boolean); errors propagate left to right; unknown function → `#NAME?`; missing sheet → `#REF!`.

### ProtectedFormula (new)
`{ source: String }` — the original `table:formula` attribute value, verbatim (for example `of:=[.A1]~[.B1]`). It always starts with `of:`, and its body is OpenFormula that uses a construct outside the language (`OfError::Unsupported`); other formulas never become protected (FR-054, ods-mapping §3 rule 6). Shows `#NAME?`; the formula bar shows `=` + the text after the first `:=` (or the whole value if there is none); it is written back byte-for-byte (FR-054). It is never shifted, remapped, or renamed.

---

## L1 — `proto123-model`

### CellContent (changed)
```
Number(f64) | Label { text, align, prefix } | Formula(Formula)
| Bool(bool) | Typed(TypedNumber) | Protected(ProtectedFormula)
```
- `same_content(&self, other) -> bool` — equality for round-trip checks: labels compare by `(text, align)` (R16); everything else by value (numbers bit-for-bit).
- `Label.text` ≤ `MAX_TEXT`; may contain `\n` and `\t` (R17).

### Worksheet (new) and Sheet (unchanged cell grid)
| Field | Type | Rule |
|---|---|---|
| `id` | `SheetId(u32)` | unique in the workbook, never reused in a session |
| `name` | `String` | unique ignoring case; see validation below |
| `cells` | `Sheet` | Spec 001 sparse grid |
| `columns` | `ColumnRuns` | widths read from a file, written back (FR-026) |

`ColumnRuns = Vec<ColumnRun { start: u32, count: u32, width: ColWidth }>`, sorted and non-overlapping, inside the grid. `ColWidth` is a validated ODF length string (`^[0-9]+(\.[0-9]+)?(in|cm|mm|pt|pc|px)$`), kept as text so it round-trips exactly.

### Workbook (changed)
| Field | Type | Rule |
|---|---|---|
| `sheets` | `Vec<Worksheet>` | 1 ..= 256, tab order (FR-001) |
| `next_id` | `u32` | id allocator |
| `meta` | `DocMeta { created: Option<String> }` | ISO 8601 date-time kept verbatim from the file (FR-027) |

Operations: `sheet(id)`, `sheet_mut(id)`, `index_of(id)`, `find(name) -> Option<SheetId>` (ignoring case), `span(a, b) -> Option<Vec<SheetId>>`, `insert_sheet(index, Worksheet)`, `remove_sheet(id)`, `set_name(id, name)`, `next_default_name() -> String` (`SheetN`, smallest unused N ≥ 1, FR-010), `populated() -> usize`.

### Sheet-name validation (FR-012)
`Workbook::check_new_name(name, except: Option<SheetId>) -> Result<(), NameRule>` where `NameRule = Empty | TooLong | Duplicate | ForbiddenChar(char) | QuoteAtEdge`. Length is counted in code points (1..=100). Forbidden: `[ ] * ? : / \`. Names read from files skip this check except uniqueness (spec Edge Cases). Duplicates in a file are a corrupt-file error.

---

## L2 — `proto123-calc`

### CalcBook (renamed from `CalcSheet`, R12)
Holds the `Workbook` and the `DependencyGraph`.
- `from_workbook(Workbook) -> (CalcBook, RecalcReport)` — one-pass graph build plus one topological evaluation of every formula (R11).
- `apply(&[(SheetId, CellAddr, Option<CellContent>)]) -> RecalcReport`.
- `add_sheet(index, Worksheet)`, `remove_sheet(id)`, `rename_sheet(id, new) -> RenameReport` — each re-resolves `name_dependents` and recalculates the affected formulas.

### DependencyGraph (changed)
| Field | Type |
|---|---|
| `precedents` | `HashMap<CellKey, Precedents>` |
| `cell_dependents` | `HashMap<CellKey, HashSet<CellKey>>` |
| `range_dependents` | `HashMap<SheetId, Vec<(CellRange, CellKey)>>` |
| `name_dependents` | `HashMap<FoldedName, HashSet<CellKey>>` |

`CellKey { sheet: SheetId, addr: CellAddr }`. A range across sheets registers one `range_dependents` entry per covered sheet. Invariant: every formula naming a sheet is in `name_dependents` under each name it uses, whether or not the name resolves.

---

## L2 — `proto123-ops`

### Step (replaces `CellDelta` as the undo unit)
```
Step { cells: Vec<SheetCellChange>, structure: Option<SheetChange> }
SheetCellChange = (SheetId, CellAddr, before: Option<CellContent>, after: Option<CellContent>)
SheetChange = Add { id, index, name } | Rename { id, old: String, new: String }
```
- Add Sheet = `Step { cells: [], structure: Add }`. Undo removes the sheet (it is empty: later edits on it were undone first, by stack order).
- Rename Sheet = `Step { cells: <every formula rewrite on every sheet>, structure: Rename }`. Undo restores the old name and the old formula texts together (US2 scenario 6).
- Existing Range Erase/Copy/Move produce `Step { cells, structure: None }` for the active sheet; Move adds rewrites on other sheets that pointed at the moved cells.
- `UndoStack` stores `Step`s; capacity unchanged (1,000).

---

## L3 — `proto123-package` (new)

| Entity | Shape / rule |
|---|---|
| `ReadLimits` | `{ input_bytes: 64 MiB, decompressed_bytes: 256 MiB, xml_depth: 128, zip_entries: 4096, sheets: 256, cells: 1_000_000, text_chars: 32_767 }` (FR-030, R20) |
| `Budget` | remaining decompressed bytes, shared across all parts read from one package |
| `Package` | parsed central directory: `entries: Vec<Entry { name, method, compressed, size, crc, local_offset, encrypted }>`, plus `first_local_name()` |
| `Package::open(&[u8], &ReadLimits)` | `Result<Package, PackageError>` |
| `Package::read(&self, name, &mut Budget)` | `Result<Vec<u8>, PackageError>` (inflate stops at the budget) |
| `PackageWriter` | `add_stored(name, bytes)`, `add_deflated(name, bytes)`, `finish(dos_time) -> Vec<u8>` |
| `GuardedReader` | `quick-xml` `NsReader` + depth, DTD, entity, and encoding guards (R4) |
| `PackageError` | `NotZip`, `Truncated`, `Corrupt(&'static str)`, `Encrypted`, `UnsupportedCompression(u16)`, `TooManyEntries`, `DuplicateEntry`, `MissingPart(String)`, `Limit(LimitKind)`, `Xml(XmlError)` |
| `LimitKind` | `InputSize`, `Decompressed`, `XmlDepth`, `Sheets`, `Cells`, `TextLength`, `GridBounds` |

---

## L3 — Codecs

### `proto123-ods`
- `read_ods(&[u8], &ReadLimits) -> Result<Loaded, OdsError>`.
- `write_ods(&Workbook, &SaveMeta) -> Vec<u8>`, where `SaveMeta { saved_at: UtcDateTime, generator: &str }`. Infallible: the model already obeys every limit.
- `OdsError`: wraps `PackageError`, plus `NotSpreadsheet { media_type }`, `MimetypeNotFirst`, `MimetypeCompressed`, `MimetypeExtraField`, `MimetypeWrongBytes`, `EncryptedPackage`, `ManifestMismatch(String)`, `DuplicateSheetName(String)`, `BadValue { part, detail }`, `Coordinate`.

### `proto123-xlsx`
- `read_xlsx(&[u8], &ReadLimits) -> Result<Loaded, XlsxError>`; `XlsxError` wraps `PackageError`, plus `Unsupported(XlsxKind)`, `MissingPart(String)`, `MissingRelationship(String)`, `SharedStringIndex(u32)`, `CellReference(String)`, `DuplicateCell(String)`, `DuplicateSheetName(String)`, `BadValue(String)`.
- `XlsxKind = Strict | MacroEnabled | Binary | Encrypted | LegacyBinary` (FR-058).

### `proto123-csv`
- `read_csv(&[u8], Delimiter, sheet_name, &ReadLimits) -> Result<Loaded, CsvError>`; `CsvError { line: u32, kind: CsvErrorKind }`, where `CsvErrorKind = UnterminatedQuote | InvalidUtf8 | TooManyRows | TooManyColumns | TextTooLong | TooManyCells | InputTooLarge`.

### Loaded (the success half of the spec's "Load Report")
`{ workbook: Workbook, report: LoadReport }`, where `LoadReport { left_out: BTreeSet<LeftOut>, protected_formulas: u32, formulas_as_values: u32, unparsed_csv_formulas: u32 }` and `LeftOut` is the R19 list. `formulas_as_values` counts `.xlsx` formulas that cannot be translated and `.ods` formulas that are not valid OpenFormula (ods-mapping §3 rule 6). Order is fixed, so the warning text is deterministic.

---

## L4 — `proto123-engine`

### Document (new — the spec's Workbook-level fields that are not cells)
| Field | Type | Rule |
|---|---|---|
| `name` | `String` | base name without extension; `workbook` for a new workbook |
| `source` | `Source = None \| Path(String) \| Picked(String) \| Url(String)` | `Path` is the host-resolved absolute path (native) |
| `format` | `SourceFormat = New \| Ods \| Xlsx \| Csv \| Tsv` | |
| `unsaved` | `bool` | FR-015 |
| `revision` | `u64` | incremented on every applied undoable step; `WriteFile` and `Push` capture it with their bytes (FR-015) |

`proposed_ods_name()` = `name + ".ods"` (FR-017, FR-059).

### SheetView (new)
`{ active: CellAddr, anchor: Option<CellAddr>, viewport: Viewport }`, kept per `SheetId` in `HashMap<SheetId, SheetView>` (FR-002). The session's current fields are the active sheet's view. Switching saves and restores them.

### HostKind, StartupConfig (new, R8)
- `HostKind = Web | Native`.
- `StartupConfig { page_url: Option<String>, initial_file: Option<String>, allow_cross_origin: bool, push_configured: bool, startup_source: Option<String> }`. Web fills the first four; native fills `push_configured` and `startup_source` (the CLI argument).

### Prompt (changed)
```
Prompt = Confirm { kind: ConfirmKind, focus }
       | Text { kind: TextKind, text, caret, focus, diag: Option<StatusArgs/key> }
       | RangeSource {..} | RangeDest {..}            // unchanged (Spec 001)
ConfirmKind = Discard(Then) | Overwrite { path } | Quit
Then        = New | Open | LoadUrl
TextKind    = SavePath | OpenPath | Url | SheetName(SheetId)
```
`ConfirmNew` from Spec 001 becomes `Confirm { kind: Discard(New) }`. Confirmations default to Cancel/No (FR-015, FR-017, FR-061).

### PendingIo (new)
`Option<Pending { token: u64, kind: PendingKind }>`, where `PendingKind = Fetch { cancellable: true } | ReadFile | WriteFile { path, overwrite } | Push`. At most one at a time (FR-039). Picker opens are not pending (R24); only `last_pick_token` is kept.

### Intent and Effect (new, R7; contract: [contracts/host-io.md](contracts/host-io.md))
`Intent` is what a command queues; `Effect` is what `take_effects(now)` returns, with bytes built at drain time.

### Status (changed, R25)
`Status { key, args: StatusArgs, hint, kind }` — no longer `Copy`.

### Command (changed)
`Command` derives `Clone` instead of `Copy`, because I/O results carry bytes and strings. New variants: [contracts/commands.md](contracts/commands.md).

### Menu catalog (changed, FR-014, FR-051)
The single `CATALOG` const becomes two static trees, `CATALOG_NATIVE` and `CATALOG_WEB`, returned by `catalog(HostKind) -> &'static [MenuNode]`. They share every branch constant except `File`: the native list ends with `Quit` (`Q`, `app.quit`), and the web list has no `Quit`. Every reader of the tree (`menu.rs`, `announce.rs`, `proto123-tui`'s `render.rs`, and the engine tests) takes it from `catalog(session.host_kind())`. `menu::verify` checks both trees, in tests and in `cargo xtask menu-commands`.

---

## L5 — `proto123-tui`

### HitTarget (changed)
Adds `SheetTab(usize)`, `AddSheet`, `TabMarker(EdgeDir::Left | EdgeDir::Right)`.

### Tab bar layout (stateless)
`tab_window(names, active, width) -> TabWindow { first, last, left_marker, right_marker }`. This is a pure function: start at tab 0 if everything through the active tab fits, otherwise grow a window outward from the active tab; names wider than 24 cells are cut to 23 plus the theme's ellipsis glyph (ASCII `~`) (FR-008). Clicking a marker selects the nearest hidden sheet on that side, so the active tab stays visible with no scroll state.

---

## State machines

### Unsaved flag (FR-015, FR-061)
```
unsaved := false   on new workbook, successful open/load, web save hand-off
unsaved := (revision != captured)   on successful native save or push (captured = revision when the bytes were built)
unsaved := true    on every applied undoable step (commit, erase, copy, move, add sheet, rename sheet, undo, redo)
```
Switching sheets, theme changes, and failed I/O never change it. Each transition queues `Intent::UnsavedChanged(bool)` (web: leave-page prompt).

### Load (Open / Load URL / startup)
```
READY ──Open/LoadUrl/New──► [unsaved?] ──yes──► DIALOG Confirm(Discard) ──No/Esc──► READY (nothing changes)
                                │no                          │Yes
                                ▼                            ▼
              web Open: Effect::PickFile(token) → READY (no pending)
              native Open / Load URL: DIALOG Text(OpenPath|Url) ──Enter──► Pending(ReadFile|Fetch) → READY [loading…]
Pending ──io.loaded(token, bytes)──► decode ──ok──► replace CalcBook, clear undo, unsaved=false, sheet 1 at A1, status (+warning)
                                       └─err──► status reason; workbook, undo, unsaved unchanged (FR-021)
Pending ──io.failed──► status reason (unchanged)        Pending ──Esc (Fetch)──► cancelled; late result ignored
```

While a `Fetch` or `ReadFile` is pending, mutating commands are refused with `status.ioBusy`; navigation, menus, and `Esc` stay available (FR-039).

### Save (native)
```
Save ──► DIALOG Text(SavePath, prefilled) ──Enter──► WriteFile{path, source, overwrite: false}   (host skips the exists check when resolved == source)
WriteFile ──io.written──► unsaved=(revision != captured), source=path, name=base, format=Ods
          ──io.failed(exists)──► DIALOG Confirm(Overwrite) ──Yes──► WriteFile{overwrite: true}
          ──io.failed(other)──► status; unchanged
```
Web Save: `Text(SavePath)` → `Effect::Download` at drain → unsaved=false.

### Push
`Push Server` → not configured: status only | pending: refused | else `Effect::Push(token, name, bytes)` → `io.pushed(ok | error message)`. `io.pushed(Ok)` clears `unsaved` only if no step was applied after the bytes were captured.
