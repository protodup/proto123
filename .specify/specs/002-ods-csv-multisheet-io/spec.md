# Feature Specification: Workbook Files, Multiple Sheets, and Remote Loading

> **Scope change (2026-11-28):** `.xlsx` support was removed by operator decision. User Story 8 (`proto123-xlsx`, FR-055 to FR-059, `contracts/xlsx-import.md`) and its tasks no longer apply. Tasks T113–T125 are kept as history. The `.xlsx`, `.xlsm`, `.xlsb`, and strict OOXML refusals went with it, and `.xls` is still refused as a legacy binary workbook.

**Feature Branch**: `002-ods-csv-multisheet-io`

**Created**: 2026-11-26

**Status**: Draft

**Input**: User description: "Implement ODF 1.3 (.ods) and CSV persistence, multi-sheet workbook tabs, and remote/local file I/O for Proto123, keeping execution 100% client-side (Rust + WebAssembly) with full keyboard and mouse parity. Scope: (1) a pure-Rust `.ods` reader and writer at L3 with no OS filesystem calls, strict ODF 1.3 package layout on write (`mimetype` first, STORED, exact bytes; valid `content.xml`, `styles.xml`, `meta.xml`, `META-INF/manifest.xml` with `manifest:version=\"1.3\"`), typed values (float, currency, percentage, date, boolean, string), OpenFormula `of:=` formulas with bracketed and cross-sheet references, row/column repetition compression on export and safe expansion on import, and hostile-input limits (uncompressed byte budget, XML depth cap, grid bounds) with typed errors; (2) an RFC 4180 CSV/TSV import and export codec with quoting and number/formula/text inference on import; (3) multiple worksheets in the model and engine, a bottom sheet tab bar operable by keyboard and mouse (add, switch, rename), and `/File` Open Local, Save .ods, Export .csv, and Load URL as registered commands; (4) web host startup loading from `?file=` or a JS config hook, browser download of `.ods`/`.csv`, and an optional async PUT/POST save callback; (5) `cargo xtask ods-conformance` with clean-room fixtures in `corpus/valid/` and `corpus/hostile/`. Out of scope (Spec 003): the expanded function catalog (VLOOKUP, IF, date and string functions), number format masks, column-width dragging, and `proto123-cli`." (The full original text is quoted in the request that started this feature.)

## Scope Summary

Spec 001 delivered one in-memory worksheet that is lost on reload. This slice makes Proto123 a real document editor. A person can open an `.ods`, `.xlsx`, or `.csv` file from their device or from a URL, work across several worksheets, and save the workbook as a standards-compliant `.ods` file. A site owner can host Proto123 next to their own spreadsheets, open one of them through a link, and optionally receive the edited `.ods` back on their server. Every file Proto123 writes opens in other ODF-compliant office suites with the same sheets, values, and formulas. Every file it reads, however damaged or hostile, is either loaded or rejected with a clear message. It never crashes the session or replaces the current work.

**In scope**: everything in the Requirements below, on both targets (web and native terminal), with only the platform differences listed in FR-051.

**Out of scope (deferred)**: the expanded OpenFormula function catalog (`VLOOKUP`, `IF`, date and string functions); number format masks (user-chosen fixed, currency, percent, and date formats); typed entry of dates, percentages, and currencies from the keyboard; column-width dragging; the headless command-line tool; deleting, moving, copying, hiding, or protecting sheets; pointing at a cell on another sheet while in `POINT` mode (cross-sheet references are typed); Copy and Move across sheets; clipboard commands; preserving styles, merged cells, comments, charts, images, and other content this slice does not model (it is reported on open, FR-022); encrypted (password-protected) files; flat single-file ODF XML; autosave and a recent-files list; dragging a file onto the window; and exporting `.csv` or `.tsv` files (constitution Principle IV: every file Proto123 writes is `.ods`). Writing `.xlsx` is never in scope: `.xlsx` is import-only (constitution Principle IV). Legacy binary, binary-workbook, macro-enabled, and strict-conformance spreadsheet packages are rejected on open (FR-058).

## Clarifications

### Session 2026-11-26

- Q: Is `.xlsx` import in this slice, or deferred? → A: In this slice (import only). Added User Story 8, FR-055 to FR-060, `.xlsx` fixtures, SC-013, and `.xlsx` cases in User Story 3, User Story 6, and the Edge Cases.
- Q: How should imported formulas that use syntax beyond the Spec 001 formula language be handled? → A: Extend the formula language to parse and evaluate OpenFormula's string literals, `&` concatenation, comparison operators, and postfix `%`, and accept any function name, so imported formulas keep tracked, adjustable references (FR-052 to FR-054). The rare reference operators (intersection and union), inline arrays, named expressions, and external references stay out of scope: such formulas are kept as protected original text and reported (FR-054).
- Q: What happens when the user leaves the app with unsaved changes (`Ctrl+Q` on native, closing or reloading the browser tab)? → A: Native Quit asks for the same confirmation as FR-015 (cancel is the default). On the web, the host turns the browser's built-in leave-page prompt on only while there are unsaved changes (FR-061).
- Q: How are `.ods` time/duration cells (ODF `time` value type) loaded and saved? → A: As a new Time value: it keeps its type, acts as a fraction of a day in formulas, displays as `HH:MM:SS`, and is saved back as `time`. `.xlsx` time-only formats map to it too (FR-024, FR-034, FR-055).
- Q: How are the absolute sheet marker (`[$Sheet2.A1]`) and ranges across several sheets (`[Sheet1.A1:Sheet3.B5]`) handled? → A: Both are fully supported. The absolute marker is kept and shown as `$Sheet2!A1`. Ranges across sheets are parsed, evaluated, and shown as `Sheet1:Sheet3!A1:B5` (FR-003, FR-062).
- Q: What is the longest text a cell or formula result can hold, and what happens past it? → A: 32,767 characters. A longer formula result is `#VALUE!`, a longer imported cell rejects the file with the limit named, and longer typed entry is refused with a diagnostic (FR-030, FR-053, FR-063).
- Q: On the web, does a Save that downloads the `.ods` clear the unsaved-changes state? → A: Yes. Starting the download counts as a successful save and clears it. Autosave stays out of scope (FR-015).
- Q: CSV/TSV export conflicts with constitution Principle IV ("output is always ODS") and `AGENTS.md` rule 16 (`.csv` is import-only). Amend the constitution or drop export? → A: Drop export. CSV/TSV is import-only in this slice: `File → Export`, FR-018, and FR-033 are withdrawn, User Story 5 covers import only, and SC-011 measures import classification (found during `/speckit-plan`).

### Session 2026-11-26 (analysis remediation, `/speckit-analyze`)

- Only `of:` formulas whose syntax is outside the language are kept as protected text. Formulas in another namespace, or `of:` text that is not valid OpenFormula, load as their cached value and are counted, so every written formula is OpenFormula (FR-054, constitution Principle IV).
- A successful save or push clears the unsaved state only when nothing changed after its bytes were captured (FR-015).
- While a load is pending, commands that change the workbook are refused, so a finished load never discards work done meanwhile (FR-039).
- A file that is not a package but is named like one (`.ods`, `.xlsx`, …) is rejected as corrupt, not read as CSV (FR-032).
- Native Quit is also `File → Quit`, so it is reachable by mouse (FR-014, FR-051, FR-061).
- ODF durations with a day field are accepted (a day is 24 hours); only year and month fields are rejected.
- Native Quit is refused while a push is in progress, so a push is never cut off mid-request (FR-061).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Save my work as `.ods` and open it again (Priority: P1)

A person builds a small model, saves it, closes the app, and later opens the file again. Everything they made comes back: sheets, values, alignment, and formulas, which recalculate to the same results. The same file also opens in another ODF-compliant office suite.

**Why this priority**: Without saving, every session is throwaway. Saving and reopening is the minimum that makes Proto123 a usable tool, and the `.ods` format is the product's promise of data ownership.

**Independent Test**: Enter numbers, labels with each alignment, and formulas on two sheets (until the sheet commands of User Story 2 exist, the second sheet comes from an opened file). Save as `.ods`. Start a new session, open the file, and compare every cell's raw content and displayed value with the original. Open the same file in an independent ODF suite and confirm the values and formulas match.

**Acceptance Scenarios**:

1. **Given** a workbook with numbers, left/right/center labels, Booleans, and formulas, **When** the user runs `File → Save`, accepts the proposed name, and later opens that file, **Then** every cell has the same raw content (labels compare by text and alignment, FR-029), alignment, and displayed value, and editing an input recalculates its dependents as before.
2. **Given** the native app and a file name that does not end in `.ods`, **When** the user saves, **Then** `.ods` is appended, and the status bar names the saved file.
3. **Given** the web app, **When** the user saves, **Then** the browser downloads the `.ods` file under the chosen name, the session keeps working with no change to the workbook's content, and the workbook no longer counts as having unsaved changes (FR-015).
4. **Given** the native app and a target file that exists and is not the file the workbook came from, **When** the user saves, **Then** the app asks before overwriting, with cancel as the default.
5. **Given** a save that fails (no permission, disk full, invalid path), **When** the failure happens, **Then** the status bar shows the reason, the workbook stays unchanged and still counts as unsaved, and any existing file at that path is left intact.
6. **Given** a saved file, **When** it is inspected, **Then** its first archive entry is the uncompressed media-type entry with the exact ODF spreadsheet media type, and all required package parts are present and agree with the package manifest.

---

### User Story 2 - Work across several worksheets (Priority: P1)

A person keeps related tables on separate sheets: for example `Income`, `Costs`, and `Summary`. They add sheets, give them meaningful names, move between them by keyboard or mouse, and write formulas on one sheet that use cells on another.

**Why this priority**: Multiple sheets are part of the ODF fidelity promise (constitution Principle IV). Files from other suites almost always have more than one sheet, so opening them needs this.

**Independent Test**: Add two sheets, rename them, enter `='Costs 2026'!B2*2` on the first sheet, change `B2` on `Costs 2026`, and check the first sheet updates. Rename `Costs 2026` and check the formula follows the new name. Repeat the switching steps with the mouse only, then with the keyboard only.

**Acceptance Scenarios**:

1. **Given** a workbook with one sheet, **When** the user clicks `[+]` in the tab bar or runs `Worksheet → Add`, **Then** a new empty sheet named `SheetN` (the smallest unused `N`) is added after the last sheet and becomes active.
2. **Given** several sheets, **When** the user presses `Ctrl+PgDn` / `Ctrl+PgUp`, runs `Worksheet → Next` / `Previous`, or clicks a tab, **Then** that sheet becomes active. Each sheet remembers its own active cell, selection, and scroll position.
3. **Given** a sheet tab, **When** the user double-clicks it or runs `Worksheet → Rename`, **Then** a prompt prefilled with the current name opens. `Enter` applies a valid new name, and `Esc` cancels with no change.
4. **Given** a formula `='Costs 2026'!B2*2` on `Income`, **When** `B2` on `Costs 2026` changes, **Then** the formula recalculates. **When** `Costs 2026` is renamed to `Costs`, **Then** the formula reads `=Costs!B2*2` and its value is unchanged.
5. **Given** a formula that names a sheet that does not exist, **When** it is committed, **Then** the cell shows `#REF!`.
6. **Given** an Add or Rename, **When** the user presses `Ctrl+Z`, **Then** that step is undone (the sheet is removed, or the old name and every formula that used it are restored), and `Ctrl+Y` redoes it. Switching sheets creates no undo step.
7. **Given** more tabs than fit on the tab bar, **When** the user switches sheets, **Then** the active tab is always visible, and scroll markers at the bar's ends show that more tabs exist and can be clicked.
8. **Given** a rename to a name that is empty, already used (ignoring case), too long, or contains a forbidden character, **When** the user presses `Enter`, **Then** the prompt stays open with a diagnostic that says which rule was broken.

---

### User Story 3 - Open a spreadsheet from my device or from a link (Priority: P1)

A person opens an existing `.ods`, `.xlsx`, or `.csv` file, either from their own device or from a web address, and keeps working on it.

**Why this priority**: Opening existing work is the other half of persistence. Loading from a URL is how a site owner shares a spreadsheet with readers of their site.

**Independent Test**: With unsaved edits in the session, open a valid `.ods` file. Confirm the app asks before discarding the edits, then shows the file's sheets and values. Repeat with a `.csv` file, with a URL, and with a corrupt file. The corrupt file must leave the current workbook untouched.

**Acceptance Scenarios**:

1. **Given** the native app, **When** the user runs `File → Open` (`Ctrl+O`), types a path to an `.ods`, `.xlsx`, `.csv`, or `.tsv` file, and presses `Enter`, **Then** the workbook is replaced by the file's content, the first sheet is active at `A1`, and the status bar names the opened file.
2. **Given** the web app, **When** the user runs `File → Open`, **Then** the browser's file picker opens. Choosing a file loads it as in scenario 1. Cancelling the picker changes nothing.
3. **Given** either target, **When** the user runs `File → Load URL`, enters a URL, and presses `Enter`, **Then** the file at that URL is fetched and loaded as in scenario 1, and the status bar shows that loading is in progress until it finishes.
4. **Given** a workbook with unsaved changes, **When** the user starts Open, Load URL, or New, **Then** the app asks for confirmation (cancel is the default) before the current workbook is discarded.
5. **Given** a file that cannot be loaded (not found, network error, refused by the server or by the browser's cross-origin rules, unsupported type, corrupt, over a limit), **When** the load fails, **Then** the status bar shows a specific reason, and the current workbook, its undo history, and its unsaved state are unchanged.
6. **Given** a successful open, **When** the user presses `Ctrl+Z`, **Then** there is nothing to undo, and the status bar says so.
7. **Given** a CSV file, **When** it is opened, **Then** the workbook has one sheet named after the file. Fields that look like plain numbers, percentages, ISO dates, `TRUE`/`FALSE`, or `=` formulas become those types. Everything else is text (FR-031).

---

### User Story 4 - Host Proto123 next to my spreadsheets and save back to my server (Priority: P2)

A site owner puts Proto123 on their static website and links readers to `…/?file=/data/budget.ods`. The page opens with that workbook already loaded. If the owner configured a save callback in the page, an editor can push the edited `.ods` back to the server from the `/` menu.

**Why this priority**: This is the "personal website" use case from the constitution (Principle V). It builds on User Stories 1 and 3.

**Independent Test**: Serve the static build next to a sample `.ods`. Open the page with `?file=` pointing to it and confirm frame 1 shows the workbook. Configure a save callback that records what it receives, run `File → Push Server`, and confirm the callback received the exact bytes a local save would produce. Configure a callback that fails and confirm the status bar reports the failure.

**Acceptance Scenarios**:

1. **Given** a page URL with `?file=<same-origin path>`, **When** the page loads, **Then** that file is fetched and loaded before the user's first input. If it fails, the app starts with an empty workbook and shows why.
2. **Given** the host page's configuration names a default file and the URL has no `?file=`, **When** the page loads, **Then** the default file is loaded.
3. **Given** `?file=` points to another origin and the host configuration does not allow cross-origin files, **When** the page loads, **Then** nothing is fetched, and the status bar says cross-origin loading is not allowed by this site.
4. **Given** a configured save callback, **When** the user runs `File → Push Server`, **Then** the callback receives the current workbook's `.ods` bytes and file name, and the status bar shows "sending" and then success or the callback's error message. Edits made while it is pending are not lost and do not change the bytes being sent.
5. **Given** no configured save callback, **When** the user runs `File → Push Server`, **Then** the status bar says server saving is not configured for this page, and nothing is sent.
6. **Given** a push in progress, **When** the user runs Push Server again, **Then** the second push is refused with a message until the first one finishes.
7. **Given** the native app started with a configured push endpoint, **When** the user runs `File → Push Server`, **Then** the `.ods` bytes are sent to that endpoint with the configured method (`PUT` or `POST`), and the outcome is reported as on the web.

---

### User Story 5 - Import data from CSV or TSV (Priority: P2)

A person opens a CSV or TSV export from another system and gets typed cells they can calculate with, then saves the result as `.ods`.

**Why this priority**: CSV is the most common way tabular data arrives from other tools. It is less important than `.ods`, which is the native format. Proto123 reads CSV and TSV but never writes them (constitution Principle IV).

**Independent Test**: Open the CSV and TSV fixtures in `corpus/valid/`, which cover every FR-031 rule. Compare every cell's type and value with the fixture's expected results. Save as `.ods` and confirm the round-trip rules of User Story 1 hold for the result.

**Acceptance Scenarios**:

1. **Given** a CSV file with numbers, percentages, ISO dates and date-times, times, `TRUE`/`FALSE` in any case, `=` formulas, and other text, **When** it is opened, **Then** each field becomes the type FR-031 gives it, and formulas recalculate.
2. **Given** a source named `.tsv` or `.tab`, **When** it is opened, **Then** fields are split on tabs instead of commas.
3. **Given** quoted fields that contain the delimiter, doubled quotes, or line breaks, **When** the file is opened, **Then** each becomes one cell with the unquoted text, and quoting does not change how the field is classified.
4. **Given** fields with leading zeros (`007`), a leading `'`, or an `=` formula that does not parse, **When** the file is opened, **Then** they load as text (without the `'`), and the load warning counts the formulas that did not parse.
5. **Given** an opened CSV, **When** the user saves, **Then** the proposed name is the source's base name with `.ods`, and an `.ods` package is written. No CSV file is ever written.

---

### User Story 6 - Damaged or hostile files never hurt the session (Priority: P2)

A person opens a file that is truncated, corrupt, or built to attack the app (a decompression bomb, absurd nesting, coordinates far outside the grid). The app refuses it with a clear message and keeps running with the current work intact.

**Why this priority**: Files and URLs come from outside the user's control, and Proto123 parses them on the user's device. A crash or freeze would lose unsaved work.

**Independent Test**: Run the conformance check against `corpus/hostile/`. Every file must be rejected with a specific typed reason, within the stated time and memory limits, and with zero aborts. Then open a few of the same files in each target and confirm the current workbook is unchanged.

**Acceptance Scenarios**:

1. **Given** an archive whose decompressed size goes over the byte budget, **When** it is opened, **Then** reading stops at the budget, and the file is rejected as "too large when decompressed".
2. **Given** XML nested deeper than the depth limit, **When** it is opened, **Then** it is rejected without deep recursion.
3. **Given** a non-empty cell repeated past the grid edge, or a workbook over the populated-cell or sheet-count limit, **When** it is opened, **Then** it is rejected with the limit named. It is never silently truncated.
4. **Given** empty rows or columns repeated past the grid edge (as other suites write for default formatting), **When** the file is opened, **Then** they are ignored without using memory, and the file loads.
5. **Given** a ZIP that is truncated, is not a ZIP, has a missing or wrong media-type entry, is encrypted, or is another kind of ODF document (for example a text document), or is an unsupported spreadsheet package (FR-058), **When** it is opened, **Then** it is rejected with a reason that names the problem. The same limits and checks apply to `.xlsx` packages.
6. **Given** a CSV with an unterminated quoted field, invalid UTF-8, or more rows or columns than the grid, **When** it is opened, **Then** it is rejected with the line number of the problem.

---

### User Story 7 - Maintainers prove ODF conformance automatically (Priority: P3)

A maintainer runs one repository command that checks every file Proto123 writes against the ODF package rules, round-trips every valid fixture, and sweeps every hostile fixture.

**Why this priority**: The `.ods` promise must not regress silently. It supports every other story but is not user-facing.

**Independent Test**: Run the conformance command on a clean checkout and confirm it passes. Seed a writer defect (for example, compress the media-type entry) and confirm the command fails and names the broken rule.

**Acceptance Scenarios**:

1. **Given** the clean repository, **When** the maintainer runs `cargo xtask ods-conformance`, **Then** it checks the package layout, XML well-formedness and namespaces, and manifest consistency of written files, round-trips every fixture in `corpus/valid/` (write, read, recalculate, compare), confirms every fixture in `corpus/hostile/` is rejected with its expected error kind, and exits non-zero on any failure with the fixture and rule named.
2. **Given** a new fixture, **When** it is added, **Then** its provenance and license are recorded in `ATTRIBUTION.md`, and the check fails if a fixture has no entry.
3. **Given** a release build, **When** the WebAssembly size is reported, **Then** the report shows the change in compressed size caused by this slice.

### User Story 8 - Open an `.xlsx` file from another tool (Priority: P2)

A person receives an `.xlsx` workbook made by another spreadsheet tool. They open it in Proto123, see its sheets, values, and working formulas, and save it as `.ods`.

**Why this priority**: Much of the spreadsheet data people receive is `.xlsx`. Reading it lets them move that data into the open `.ods` format (constitution Principle IV). It ranks below `.ods` because Proto123 never writes `.xlsx`.

**Independent Test**: Open each `.xlsx` fixture in `corpus/valid/`. Compare sheets, cell types, values, and formulas with the fixture's expected results. Change an input cell and check its translated dependents recalculate. Save as `.ods` and confirm the round-trip rules of User Story 1 hold for the result.

**Acceptance Scenarios**:

1. **Given** an `.xlsx` file with several sheets, numbers, shared and inline text, Booleans, error values, dates, and percentages, **When** it is opened, **Then** each sheet appears in order with its name, and each cell has the matching type and value.
2. **Given** formulas with relative, absolute, cross-sheet, and quoted-sheet references, and shared formulas that cover a block of cells, **When** the file is opened, **Then** every formula is shown in Proto123's canonical form, refers to the same cells as in the source, and recalculates when an input changes.
3. **Given** a formula that cannot be translated (for example an array formula, a structured table reference, or a reference to another workbook), **When** the file is opened, **Then** that cell holds the formula's last stored result as a plain value, and the load warning says how many formulas were replaced by their values.
4. **Given** an opened `.xlsx` file, **When** the user saves, **Then** the proposed name is the source's base name with `.ods`, and the result is an `.ods` package. Nothing in `.xlsx` format is ever written.
5. **Given** a workbook that uses the 1904 date system, **When** it is opened, **Then** its dates show the same calendar days as in the source.
6. **Given** a legacy binary `.xls`, a binary `.xlsb`, a macro-enabled workbook, an encrypted workbook, or a strict-conformance package, **When** it is opened, **Then** it is rejected with a message that names the kind of file and says it is not supported.

### Edge Cases

- **Unsupported content on open**: Styles, number formats, merged cells, comments, charts, images, hidden rows, and rich-text formatting are not modeled in this slice. Opening a file that has them loads the supported content and shows one status-bar warning naming the kinds of content that were left out and saying that saving will not include them. This is never silent (FR-022).
- **Formulas the engine cannot calculate yet**: An imported formula that uses a valid OpenFormula function not implemented yet (for example `VLOOKUP`) keeps its function name and arguments, shows `#NAME?`, and is saved back unchanged. Formulas that use string literals, `&`, comparison operators, or postfix `%` are parsed and calculated (FR-052, FR-053). Formulas that use syntax still outside the language are kept as protected original text and reported (FR-054).
- **Cached values**: Every saved formula cell carries its computed value and type, so other suites show correct values before they recalculate. A formula whose result is an error is saved with the error token as its text and no numeric value. On open, Proto123 recalculates and does not trust cached values.
- **Numbers**: Every number is saved in a form that reads back to exactly the same double-precision value. Non-finite values are never written; they are already error tokens (Spec 001 FR-009).
- **Dates, times, percentages, currency**: Imported cells of these types keep their type and value, behave as numbers in formulas (dates as day serial numbers, ODF default null date `1899-12-30`; times as fractions of a day, so `12:00:00` is `0.5`), and are saved back with the same type. Currency keeps its currency code. Overwriting such a cell by typing follows the Spec 001 entry rules.
- **Text details**: Multiple paragraphs, line breaks, tabs, and runs of spaces in an imported text cell are kept and saved back unchanged. The grid shows such text on one line.
- **Empty sheets and empty workbook**: An empty sheet is saved and read back as an empty sheet with its name. A new, empty workbook can be saved.
- **Sheet names from files**: Names in an opened file are accepted as they are, even if they would break the rename rules (FR-012), as long as they are unique. Formulas quote them as needed. Duplicate sheet names in a file are rejected as a corrupt file.
- **Opening a CSV or `.xlsx`, then saving**: The proposed save name is the source's base name with `.ods`, so an `.ods` package is never written over the source file.
- **`.xlsx` peculiarities**: Text made of several formatted runs is joined into plain text (the formatting is reported as left out). Cells that only carry formatting are not loaded as cells. Function names that `.xlsx` stores with a version prefix for newer functions are shown without the prefix and evaluate to `#NAME?` until implemented. Chart sheets and dialog sheets are skipped and reported. Hidden sheets are loaded as normal sheets, and their hidden state is reported as left out.
- **Text results**: A formula whose result is text is left-aligned like a label. A formula whose result is a Boolean shows `TRUE` or `FALSE`.
- **Text length limit**: No text value is ever longer than 32,767 characters (Unicode code points). A chain of `&` formulas that doubles its text on every row stops with `#VALUE!` at the first result past the limit, without building the long text first. An `.ods`, `.xlsx`, or CSV cell over the limit rejects the file with the limit named, and for CSV the line number (FR-063).
- **Large but legitimate repetition**: A non-empty cell repeated many times inside the grid (for example a column of 50,000 zeros) is loaded as that many cells, within the populated-cell limit.
- **Very wide content in CSV**: Ragged rows (different field counts) load. Missing fields are empty cells.
- **Empty CSV**: Loads as one empty sheet.
- **Browser key defaults**: `Ctrl+S` and `Ctrl+O` run Proto123's commands and do not open the browser's own save or open dialogs.
- **File picker activation**: On the web, the file picker opens within the same keypress or click that ran `File → Open`, because browsers block pickers opened later.
- **Leaving with unsaved changes**: Native Quit (`Ctrl+Q`) with unsaved changes asks for confirmation, with cancel as the default. On the web, closing or reloading the tab shows the browser's own leave-page prompt while there are unsaved changes, and no prompt otherwise (FR-061).
- **Load while loading**: A second Open or Load URL started while one is in progress is refused with a message. Edits are refused with a message until the load finishes or is cancelled, so a finished load never discards work done while it was pending. `Esc` while a URL fetch is in progress cancels it and leaves the workbook unchanged.
- **Cycles across sheets**: A cycle through several sheets is detected and shown as `#CIRC!` like any other cycle.
- **Ranges across sheets**: `SUM(Jan:Mar!B2)` adds `B2` on `Jan`, on `Mar`, and on every sheet between them in tab order. A new sheet is appended after the last sheet, so it joins such a range only when it lands between the two end sheets, which happens only if the last sheet is not one of them. Endpoints written in reverse tab order are shown and saved in tab order (FR-062).
- **Deterministic output**: Saving the same workbook twice with the same save time produces identical bytes on both targets.
- **Minimal terminals**: The tab bar, prompts, and file messages use only theme glyphs, so they work in the 16-color and ASCII profiles. Every new key binding that uses a modifier (`Ctrl+PgUp`, `Ctrl+PgDn`, `Ctrl+O`, `Ctrl+S`) also has a `/` menu path, because the Linux console does not report some of them.

## Requirements *(mandatory)*

### Functional Requirements

**Workbook and sheets**

- **FR-001**: A workbook MUST hold an ordered list of one or more worksheets, up to 256. Each sheet has a unique name (ignoring case) and its own sparse cells, each with the Spec 001 grid limits. Spec 001 FR-001 ("one worksheet") is replaced by this requirement.
- **FR-002**: Exactly one sheet MUST be active. Cell entry, navigation, selection, Range commands, and Copy/Move prompts act on the active sheet. Each sheet MUST keep its own active cell, selection, and scroll position across switches.
- **FR-003**: Formulas MUST support references to cells and ranges on other sheets. The formula bar MUST show them in the canonical form `SheetName!A1` and `SheetName!A1:B10`, with the name in single quotes when it is not a plain identifier (`'Costs 2026'!B2`) and embedded `'` doubled. The sheet part MAY carry an absolute marker (`$Sheet2!A1`, `$'Costs 2026'!B2`), which MUST be kept through editing, renames, and save and open. Because Copy and Move across sheets are out of scope, the marker changes no behavior in this slice. A reference to a sheet that does not exist MUST produce `#REF!`.
- **FR-004**: Recalculation and cycle detection (Spec 001 FR-013, FR-014) MUST work across sheets: a change recalculates only its dependents, wherever they are, and cycles through several sheets show `#CIRC!`.
- **FR-005**: Range Copy and Range Move (Spec 001 FR-019, FR-020) MUST keep working on the active sheet. References that point at another sheet keep their sheet part. A Move MUST redirect references on any sheet that pointed at the moved cells.
- **FR-062**: A reference MAY span several sheets: `First:Last!A1` or `First:Last!A1:B10` in the formula bar (each name quoted by the FR-003 rule), `[First.A1:Last.B10]` in OpenFormula. It covers the given cells on both end sheets and on every sheet between them in tab order. Function arguments (for example `SUM`, `COUNT`) use every covered cell. A range across sheets used where one value is needed produces `#VALUE!`, and one whose end sheet does not exist produces `#REF!`. Renaming an end sheet updates the reference. A change to any covered cell recalculates its dependents (FR-004). Range Move does not redirect a range across sheets, because Move acts on one sheet only.

**Sheet tab bar**

- **FR-006**: The bottom status row MUST show the sheet tabs in order, followed by an add button `[+]`. The active tab MUST be marked with a non-color cue (inverted video plus brackets or a marker) that stays visible in the monochrome and ASCII themes.
- **FR-007**: Clicking a tab MUST make that sheet active. Double-clicking a tab MUST open the rename prompt for it. Clicking `[+]` MUST add a sheet (FR-010). Tabs and `[+]` MUST show a hover highlight.
- **FR-008**: When the tabs do not fit, the bar MUST keep the active tab visible and show clickable scroll markers at each end that has hidden tabs. A name too long for the bar MUST be shortened with a visible marker, never cut off silently.
- **FR-009**: `Ctrl+PgDn` and `Ctrl+PgUp` MUST switch to the next and previous sheet, stopping at the last and first. The same commands MUST be in the `Worksheet` menu (FR-016).

**Sheet commands**

- **FR-010**: Adding a sheet MUST append an empty sheet named `SheetN`, using the smallest `N` ≥ 1 that no sheet uses, and make it active. Adding beyond 256 sheets MUST be refused with a message.
- **FR-011**: Renaming a sheet MUST update every formula, on every sheet, that refers to it, so their values are unchanged.
- **FR-012**: A new sheet name MUST be 1 to 100 characters, MUST NOT match another sheet's name ignoring case, MUST NOT contain `[ ] * ? : / \`, and MUST NOT start or end with `'`. A rejected name keeps the prompt open with a diagnostic naming the broken rule.
- **FR-013**: Add Sheet and Rename Sheet MUST each be one undo step (Spec 001 FR-018). Switching sheets MUST NOT create an undo step.

**File commands and menus**

- **FR-014**: The `File` menu MUST be: `New` (`N`), `Open` (`O`), `Load URL` (`L`), `Save` (`S`), `Push Server` (`P`). `Ctrl+O` MUST run Open and `Ctrl+S` MUST run Save. On the native target, `File` also ends with `Quit` (`Q`), which runs the FR-061 Quit command. Each entry MUST run a registered command.
- **FR-015**: Open, Load URL, and New MUST ask for confirmation when the workbook has unsaved changes, with cancel as the default. "Unsaved changes" means any mutating command since the workbook was created, opened, or last saved as `.ods` locally or pushed successfully. On the web, a Save counts as successful once the core has handed the bytes to the host and the download has started. The page cannot confirm that the user kept the file. Spec 001 FR-022's condition ("the workbook has content") is replaced by this one. Edits applied after a save or push captured its bytes keep the workbook unsaved.
- **FR-016**: The `Worksheet` menu MUST be added: `Add` (`A`), `Rename` (`R`), `Next` (`N`), `Previous` (`P`). With FR-014, the Spec 001 menu tree in FR-026 becomes: `File → New, Open, Load URL, Save, Push Server` (plus `Quit` on native, FR-014); `Edit → Undo, Redo`; `Range → Erase, Copy, Move`; `Worksheet → Add, Rename, Next, Previous`; `View → Theme`. `docs/interaction-spec.md` §1, §3, §4.3, and §5, `docs/feature-names.md` §4, and `docs/parity-checklist.md` MUST be updated to match in the same change.
- **FR-017**: Save MUST open a prompt prefilled with the proposed file name: the current document's name with `.ods`, or `workbook.ods` for a new workbook. `.ods` MUST be appended when missing. On the native target, a relative name resolves against the working directory, and an existing file other than the document's own source MUST need overwrite confirmation (cancel is the default).
- **FR-018**: *(Withdrawn during planning: CSV/TSV export is out of scope, constitution Principle IV. See Clarifications.)*
- **FR-019**: Every prompt in this slice (file name, path, URL, sheet name, confirmations) MUST use the `DIALOG` mode and be fully operable by keyboard (typing, caret keys, `Enter`, `Esc`) and mouse (click on the field to place the caret, hover and click on every button).
- **FR-020**: After a successful open, the first sheet MUST be active at `A1`, the undo and redo history MUST be empty, the workbook MUST count as having no unsaved changes, and the status bar MUST name the document.
- **FR-021**: A failed open, load, save, or push MUST leave the workbook, its undo history, and its unsaved state unchanged, and MUST show a specific reason (Spec 001 FR-043). Native saves MUST NOT leave a partly written file in place of an existing one.
- **FR-022**: When an opened file has content this slice does not model, the load MUST succeed for the supported content and MUST show one warning naming the kinds of content left out (for example "styles, comments") and saying that saving will not include them. The same warning MUST count formulas kept as protected text (FR-054) and formulas replaced by their values (FR-054, FR-056).

**`.ods` reading and writing**

- **FR-023**: Every saved `.ods` MUST be an ODF 1.3 spreadsheet package: the first archive entry is `mimetype`, stored uncompressed, with no extra fields, containing exactly `application/vnd.oasis.opendocument.spreadsheet` with no trailing newline; `content.xml`, `styles.xml`, `meta.xml`, and `META-INF/manifest.xml` are present and well-formed; the manifest declares version `1.3`, the root entry with the spreadsheet media type, and every other part in the package, and lists nothing that is not there. All XML uses the standard ODF namespaces (`docs/odf-conformance.md` §2).
- **FR-024**: Saving MUST write every sheet in order with its name, and every populated cell with its type and value: number as `float`, currency as `currency` with its currency code, percentage as `percentage`, date and date-time as `date` with an ISO 8601 value, time as `time` with an ISO 8601 duration value (`PT12H30M00S`), Boolean as `boolean`, text as `string`, and label alignment as a paragraph alignment style. Formula cells MUST be written as `of:=` OpenFormula with bracketed references (`[.A1]`, `[.A1:.B10]`, `[Sheet2.A1]`, `['Costs 2026'.B2]`, `[$Sheet2.A1]`, `[Sheet1.A1:Sheet3.B10]`) plus their cached result (see Edge Cases).
- **FR-025**: Saving MUST collapse runs of empty cells and empty rows with the ODF column-repeat and row-repeat attributes, so file size grows with the populated cells, not with the cells' coordinates.
- **FR-026**: Opening an `.ods` MUST restore sheet names and order, cell positions, types, values, alignment, formulas, and column widths. Column widths read from a file MUST be written back on save. In this slice they do not change the on-screen column width.
- **FR-027**: `meta.xml` MUST name the generator (`Proto123/<version>`) and record the modification time of the save in UTC. A creation time read from an opened file MUST be kept. Save times MUST come from the host, so the shared core stays free of platform clock calls.
- **FR-028**: Saving the same workbook with the same save time MUST produce byte-identical files on the web and native targets.
- **FR-029**: A workbook written by Proto123 and read back MUST be equal to the original in sheets, names, order, raw content (labels compare by text and alignment: an unneeded `'` prefix on left-aligned text is not kept, research R16), types, values, alignment, and formulas, and MUST recalculate to the same displayed values.

**Hostile-input limits**

- **FR-030**: Reading MUST enforce these default limits and reject the file with a typed error naming the limit when one is exceeded: input file size 64 MiB; total decompressed size of the package parts read 256 MiB, counted while decompressing; XML nesting depth 128; 256 sheets; 1,000,000 populated cells per workbook; 32,767 characters per text value (FR-063); and the Spec 001 grid bounds for any non-empty cell. Empty repeats past the grid edge MUST be ignored without allocation. External entities and document type definitions MUST NOT be expanded. No input MAY cause an abort, unbounded recursion, or a hang.
- **FR-063**: A text value (typed label, imported text cell, text formula result, or protected formula text) MUST be at most 32,767 characters, counted as Unicode code points. A formula whose text result would be longer MUST produce `#VALUE!`, and the check MUST happen before the long text is built. A file with a longer text cell MUST be rejected under FR-030. Committing a typed entry longer than the limit MUST be refused, with the editor kept open and a diagnostic naming the limit.

**CSV and TSV (import only)**

- **FR-031**: CSV/TSV import MUST follow RFC 4180 (quoted fields, doubled quotes, delimiters and line breaks inside quotes, LF or CRLF line ends), MUST accept UTF-8 with or without a byte-order mark, and MUST classify each field in this order: empty → empty cell; starts with `=` → formula (if it does not parse, it is kept as text and counted in one load warning); starts with `'` → text without the `'`; a plain number (Spec 001 FR-004) that does not have leading zeros (`007`, which stays text) → number; a plain number followed by `%` → percentage; an ISO 8601 date or date-time (a space may replace the `T`) → date; a time `HH:MM` or `HH:MM:SS` → time; `TRUE` or `FALSE`, ignoring case → Boolean; anything else → text. Quoting a field does not change its classification. Surrounding spaces are ignored when matching numbers, percentages, dates, and times; labels keep the field text exactly.
- **FR-032**: The delimiter MUST be the tab for `.tsv` and `.tab` sources and the comma otherwise. The format MUST be detected from the content first: a ZIP package with the ODF spreadsheet media-type entry is `.ods`; a ZIP package whose main part is a spreadsheet workbook (FR-055) is `.xlsx`; any other ZIP package is rejected; a compound file (legacy binary or encrypted workbook) is rejected (FR-058); a file that is not a package but whose extension names a package format (`.ods`, `.ots`, `.odt`, `.xlsx`, `.xlsm`, `.xlsb`, or `.xls`, research R18) is rejected as corrupt; anything else is read as CSV or TSV by extension. A mismatch between extension and content follows the content.
- **FR-033**: *(Withdrawn during planning: CSV/TSV export is out of scope, constitution Principle IV. See Clarifications.)*

**Display of the new value types**

- **FR-034**: Without number format masks (deferred), imported typed values MUST display as: date `DD-MMM-YY` in English (`26-Nov-26`), date-time as its date, time as `HH:MM:SS` (hours may exceed 23 for durations, and negative durations get a leading `-`), percentage as the value × 100 in the general format with `%`, and currency in fixed 2 decimals. The control line's format tag MUST show the type (`(D)`, `(T)`, `(P)`, `(C)` with the currency code). The formula bar MUST show dates in ISO 8601, times as `HH:MM:SS`, and other types as their underlying number. Spec 001 FR-006's overflow and digit rules apply.

**Remote loading and server push**

- **FR-035**: Load URL MUST accept `http` and `https` URLs, and on the web also paths relative to the page. On the web, the host MUST fetch the bytes and pass them to the core. On the native target, the app MUST fetch them over HTTP(S) with a 30-second timeout. Both MUST enforce the 64 MiB input limit while receiving and report HTTP status errors.
- **FR-036**: On the web, cross-origin URLs (from `?file=` or Load URL) MUST be refused unless the host page's configuration explicitly allows them.
- **FR-037**: On startup, the web host MUST load the file named by the `?file=` query parameter, or else the default file named in the host page's configuration, if any. The native app MUST load a path or URL given as its command-line argument. If the startup load fails, the app MUST start with an empty workbook and show the reason.
- **FR-038**: Push Server MUST send the current workbook's `.ods` bytes, as Save would write them, and the document's `.ods` file name to the configured destination: on the web, the async callback in the host page's configuration; on the native target, an endpoint URL and method (`PUT` or `POST`) given at startup, with an optional authorization token read from an environment variable. The destination MUST NOT be settable from a URL query parameter or from file content. Without a configured destination, Push Server MUST report that it is not configured and send nothing.
- **FR-039**: Only one load or push MAY be in progress at a time. While a load or push is pending, the status bar MUST show it, the session MUST stay responsive, and `Esc` MUST cancel a pending URL load. A push captures the bytes when it starts. While a load is pending, commands that change the workbook MUST be refused with a message; navigation, selection, and menus stay available.
- **FR-040**: The authorization token and any credentials MUST NOT appear in the status bar, the live region, error messages, or logs.

**Web host boundary**

- **FR-041**: The web host's added work MUST be limited to: fetching bytes for the core, opening the file picker when the core asks, downloading bytes the core produced under the name the core gave, calling the configured save callback with bytes from the core, turning the browser's leave-page prompt on or off when the core reports a change in unsaved state (FR-061), and passing results and errors back to the core. File-type detection, parsing, serialization, naming, and every user-visible message MUST live in the shared core (Spec 001 FR-037).
- **FR-042**: The core MUST tell the host which keys it consumed, so that the host prevents the browser's default action for them (for example `Ctrl+S`, `Ctrl+O`, `Ctrl+PgDn`) and not for other keys.

**Layering, strings, and accessibility**

- **FR-043**: The `.ods`, `.xlsx`, and CSV codecs MUST work on bytes in memory only, with no filesystem, network, clock, or platform calls, and MUST build for both the WebAssembly and native targets. File and network access live only in the two app adapters.
- **FR-044**: All new user-facing text (menu labels and descriptions, prompts, diagnostics, warnings) MUST come from the central string catalog (Spec 001 FR-027) and follow `docs/feature-names.md`.
- **FR-045**: The live region (web) and the on-screen status (native) MUST announce: sheet switches (name and position, for example "Costs, sheet 2 of 3"), sheet add and rename, load start, success, and failure, and save and push outcomes.

**Conformance verification**

- **FR-046**: `cargo xtask ods-conformance` MUST check every rule in FR-023 on files the writer produces; check well-formedness and namespaces of every XML part; round-trip every fixture in `corpus/valid/` (read, write, read, recalculate, compare to the fixture's expected values); import every `.xlsx` fixture in `corpus/valid/` and compare it to its expected values and canonical formulas; confirm every fixture in `corpus/hostile/` is rejected with its recorded error kind and without an abort; and exit non-zero, naming the fixture and rule, on any failure.
- **FR-047**: `corpus/valid/` MUST include at least: a multi-sheet workbook with every supported value type and alignment; formulas with same-sheet, cross-sheet, quoted-name, absolute-sheet, range, and across-sheet range references (FR-062); a sheet with sparse far-apart cells that exercises row and column repetition; an empty workbook; a file with unsupported content (FR-022); a CSV and a TSV covering every FR-031 rule; formulas using every operator and literal of FR-052; and `.xlsx` workbooks covering every case in User Story 8 (shared formulas, both date systems, untranslatable formulas). `corpus/hostile/` MUST include at least: a truncated ZIP, a non-ZIP, a compressed media-type entry, a media-type entry that is not first, a wrong media type, an encrypted package, a decompression bomb, over-deep XML, a non-empty repeat past the grid edge, a populated-cell-limit breach, a sheet-count-limit breach, duplicate sheet names, a cyclic formula, a text cell over the length limit, a chain of `&` formulas that doubles its text past the length limit (FR-063), malformed CSVs (unterminated quote, invalid UTF-8, too many columns), and `.xlsx` packages that are truncated, encrypted, macro-enabled, strict-conformance, a decompression bomb, missing their workbook part, or pointing at missing sheet parts or shared-string indexes out of range.
- **FR-048**: Every fixture MUST be original clean-room work, with its provenance and license in `ATTRIBUTION.md`, and the conformance check MUST fail for a fixture with no entry.
- **FR-049**: Every crash, hang, or abort fix in the codecs MUST add its triggering input to `corpus/hostile/` (AGENTS.md rule 30).

**Targets**

- **FR-050**: Both targets MUST pass the same automated scenario suite for User Stories 1–3, 5, and 8, run against the shared core with each target's input translation and an in-memory stand-in for the file, network, and picker adapters.
- **FR-051**: The allowed platform differences in this slice are: Open uses the browser's file picker on the web and a typed path on native; Save downloads on the web and writes a file on native (so overwrite confirmation is native-only); remote loading uses the browser's fetch (with its cross-origin rules, FR-036) on the web and the app's own HTTP client on native; the Push Server destination is a host-page callback on the web and a startup option on native; and startup loading comes from the page URL or host configuration on the web and from the command-line argument on native; and leaving with unsaved changes uses the app's own confirmation on native and the browser's leave-page prompt on the web (FR-061); and `File → Quit` exists only on native, because a page cannot close itself. Spec 001 FR-050 still applies.

**Formula language additions** (extend Spec 001 FR-007 to FR-012)

- **FR-052**: The formula language MUST add string literals in double quotes (embedded `"` written as `""`), the concatenation operator `&`, the comparison operators `=`, `<>`, `<`, `<=`, `>`, `>=`, and the postfix percent operator `%`. Any function name MUST be accepted when parsing, with any number of arguments, including none. Precedence, from tightest to loosest, MUST follow OpenFormula: prefix `-` and `+`; postfix `%`; `^`; `*` and `/`; `+` and `-`; `&`; comparisons. All binary operators are left-associative. Users can type these forms too, and the formula bar shows them in canonical form.
- **FR-053**: Evaluation MUST follow these rules. `%` divides by 100. `&` joins the text forms of its operands: numbers in the general format without a column-width limit (Spec 001 FR-006 step 1), Booleans as `TRUE`/`FALSE`, Empty as empty text. Comparisons return a Boolean: numbers compare by value, text compares ignoring case, Empty compares as 0 against a number and as empty text against text, and values of different types order Number < Text < Boolean. Errors spread through every new operator (Spec 001 FR-010). Arithmetic on text still produces `#VALUE!`. A `&` result longer than 32,767 characters produces `#VALUE!` (FR-063). A function name that is not implemented produces `#NAME?`, keeps its name and arguments, and is saved back unchanged. A formula result may be Text or Boolean.
- **FR-054**: A formula in an opened `.ods` file that uses syntax still outside the language (the reference intersection and union operators, inline arrays, named expressions, or references to other documents) MUST be kept as protected text: the cell shows `#NAME?`, the formula bar shows the original formula, the original text is written back unchanged on save, and the load warning (FR-022) says that such formulas are not updated when cells move or sheets are renamed. Editing such a cell replaces it like any other entry. Only OpenFormula (`of:`) formulas are kept as protected text. A formula in another formula namespace, or an `of:` formula that is not valid OpenFormula, is replaced by its cached value and counted in the load warning (FR-022), so every formula Proto123 writes is OpenFormula (constitution Principle IV).

**`.xlsx` reading** (import only)

- **FR-055**: Open, Load URL, and startup loading MUST accept `.xlsx` workbooks (the transitional Office Open XML spreadsheet package). Reading MUST restore the worksheets in order with their names, and every cell's position and value: numbers; text from the shared-text table, inline text, and text formula results; Booleans; error values, mapped to the matching Proto123 error token or `#VALUE!` when there is none; dates and date-times (numbers whose number format has date fields, in both the 1900 and 1904 date systems); times (numbers whose number format has only time fields); and percentages (numbers whose number format shows `%`). Other number formats load as plain numbers and are reported as left out (FR-022).
- **FR-056**: `.xlsx` formulas MUST be translated into the canonical formula form, covering relative and absolute references, ranges, cross-sheet and quoted-sheet references, ranges across sheets (`Sheet1:Sheet3!A1:B5`), every operator and literal of FR-052, functions (with the format's version prefixes removed), and shared formulas, which MUST be expanded so each covered cell gets its own correctly shifted formula. A formula that cannot be translated (array formulas, structured table references, references to other workbooks, named expressions, or syntax outside FR-052) MUST become its stored result as a plain value, counted in the load warning. A formula without a stored result becomes `#NAME?` and is counted the same way.
- **FR-057**: Reading `.xlsx` MUST enforce every limit and rule of FR-030, MUST reject references from the package's internal relationships to parts that do not exist, and MUST reject shared-text indexes and cell positions out of range, each with a typed error and never an abort.
- **FR-058**: Opening MUST reject, with a message naming the kind of file: legacy binary spreadsheets, binary workbooks, macro-enabled workbooks, encrypted workbooks, and strict-conformance packages. Proto123 never writes `.xlsx` (constitution Principle IV).
- **FR-059**: After opening an `.xlsx` file, Save and Push Server MUST propose and use the source's base name with `.ods` (FR-017).
- **FR-060**: User-facing text MUST name the format only factually (`.xlsx`), never by another company's product name (`docs/feature-names.md`).

**Leaving the app**

- **FR-061**: On the native target, Quit (`Ctrl+Q` and `File → Quit`) MUST be a registered command. When the workbook has unsaved changes (FR-015), it MUST ask for confirmation, with cancel as the default, before exiting. While a push is in progress, native Quit MUST be refused with a message, so a push is never cut off mid-request; the 30-second HTTP timeout bounds the wait. On the web, the core MUST tell the host whenever the unsaved state changes. While there are unsaved changes, the host MUST turn on the browser's built-in leave-page prompt, and it MUST turn the prompt off when there are none. The page draws no dialog of its own on close.

### Key Entities

- **Workbook**: The ordered list of sheets, the active sheet, the document name and source (none, local file, picked file, or URL) with its format, the unsaved-changes flag, and document metadata (creation time) read from a file.
- **Worksheet**: A unique name, its sparse cells, the column widths read from a file, and its own remembered active cell, selection, and scroll position.
- **Value** (extended): Spec 001's Empty, Number, Text, Boolean, and Error, plus Currency (amount and currency code), Percentage (a ratio), Date, Date-time, and Time (a duration stored as a fraction of a day). Formula results can now be Text or Boolean as well as Number or Error.
- **Sheet Reference**: The sheet part of a cell or range reference in a formula: one sheet, or a first and last sheet for a range across sheets (FR-062), each with an optional absolute marker. It follows sheet renames.
- **Protected Formula**: An imported `.ods` formula kept as its original text because it uses syntax outside the language (FR-054). It shows `#NAME?` and is written back unchanged.
- **Document Package**: The `.ods` archive: the media-type entry, content, styles, metadata, and manifest.
- **Load Report**: The outcome of reading a file: success with zero or more warnings (left-out content kinds, unparseable CSV formulas, formulas kept as protected text, formulas replaced by values in `.ods` and `.xlsx`), or a typed error (I/O, network, cross-origin refused, unsupported type, corrupt package, limit exceeded with the limit's name, malformed CSV with its line).
- **Read Limits**: The byte, depth, sheet-count, and cell-count limits of FR-030.
- **Push Destination**: The configured web callback or native endpoint, method, and optional token. It is set only by whoever deploys or launches Proto123.
- **Pending I/O**: The one load or push in progress, with its kind and whether it can be cancelled.

## Constitution Check *(required by the constitution's Development Workflow & Quality Gates)*

1. **No per-cell document elements (I)**: The tab bar and every prompt are drawn on the same single canvas (FR-006, FR-019). The only new page element is the browser's own file input used by the picker (FR-041), which holds no cell content. ✅
2. **Keyboard and mouse for every interaction (III)**: Tabs by click, double-click, `[+]`, and hover (FR-007); keys and `/` menu paths for every sheet and file command (FR-009, FR-014, FR-016); prompts by both (FR-019). ✅
3. **Logic stays in the shared core (II)**: The codecs work on bytes only (FR-043); detection, naming, and messages are in the core; the web host and native adapter only move bytes (FR-041). ✅
4. **Both targets (II)**: All stories run on both targets, with the differences listed in FR-051 and a shared scenario suite (FR-050). ✅
5. **ODF compliance (IV)**: Package layout, types, multiple sheets, and OpenFormula (FR-023 to FR-029), verified automatically (FR-046 to FR-048). Content this slice does not model is reported, not dropped silently (FR-022). `.xlsx` and CSV/TSV are read only, and every file written is `.ods` (FR-058, FR-059; CSV export withdrawn, see Clarifications). ✅
6. **16 ms budget and WebAssembly size (I)**: Editing and sheet switching keep the Spec 001 budget (SC-008). Loads and pushes show progress and keep the session responsive (FR-039). The size change is reported (User Story 7, SC-010). ✅
7. **Minimal-terminal profile (V)**: The tab bar uses theme glyphs and non-color cues (FR-006), and every modified key has a menu path (Edge Cases). Native file open, save, HTTP load, and push need no graphical session. ✅

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of the fixtures in `corpus/valid/` round-trip with identical sheets, raw content (labels by text and alignment, FR-029), types, values, alignment, and formulas, and identical displayed values after recalculation. Numbers are bit-identical.
- **SC-002**: 100% of the `.ods` files Proto123 writes in the automated suite pass every package rule in FR-023. In a manual release check, they open without a repair prompt in a current independent ODF-compliant office suite and show the same values and formulas.
- **SC-003**: 100% of the fixtures in `corpus/hostile/` are rejected with their expected error kind, with zero aborts. Each is rejected within 2 seconds, with memory bounded by the FR-030 limits (a limit error stops reading before they are passed).
- **SC-004**: On the reference machine, a workbook of 3 sheets and 100,000 populated cells (a quarter of them formulas) opens, including recalculation, in under 2 seconds and saves in under 2 seconds on both targets.
- **SC-005**: A saved `.ods` of a sheet with 10 cells spread across the grid's far corners is smaller than 20 KB.
- **SC-006**: A first-time user can save a workbook, start over, and open it again in under 60 seconds, using the keyboard only or the mouse only.
- **SC-007**: 100% of the new commands (sheet and file) can be reached by keyboard and by mouse, and 100% of the menu entries run a registered command.
- **SC-008**: With 3 sheets of 10,000 populated cells each, switching sheets and editing a cell that other sheets depend on each produce their updated frame within 16 ms.
- **SC-009**: In 100% of the tested failure paths (missing file, network error, cross-origin refusal, corrupt file, failed save, failed push), the workbook, undo history, and unsaved state are unchanged afterwards.
- **SC-010**: The compressed WebAssembly size before and after this slice is reported, and the plan justifies the increase.
- **SC-011**: 100% of the fields in the CSV and TSV fixtures in `corpus/valid/` load with the type and value FR-031 gives them, and the resulting workbook passes the User Story 1 round-trip rules after saving as `.ods`.
- **SC-012**: 100% of the shared scenarios for User Stories 1–3, 5, and 8 end in the same workbook and session state on both targets.
- **SC-013**: 100% of the `.xlsx` fixtures in `corpus/valid/` open with the expected sheets, types, values, and canonical formulas. Every translated formula recalculates to its stored result in the source.
- **SC-014**: 100% of the formula examples for FR-052, FR-053, FR-062 (ranges across sheets and absolute sheet markers), and FR-063 (text length limit) in the conformance fixtures produce the exact expected value or error, and keep the same canonical text after an `.ods` round-trip.

## Assumptions

- **Spec location**: Specs live in `.specify/specs/`, as `AGENTS.md` and Spec 001 do.
- **Requirement changes to Spec 001**: This slice replaces Spec 001 FR-001 (one sheet), FR-026 (menu tree), and the confirmation condition of FR-022. The new menu labels follow the layout already sketched in `docs/interaction-spec.md` §1 (`Worksheet`) and `docs/web-integration.md` (`Push Server`, `Ctrl+S`).
- **Push is separate from Save**: Save always writes or downloads locally. Sending to a server is the explicit `File → Push Server` command, as `docs/web-integration.md` already describes, so a user always knows whether data left the device (constitution Principle V: no upload unless configured).
- **Same-origin by default**: Following `docs/web-integration.md` §4, the web app loads only same-origin files unless the host page allows more. This stops crafted `?file=` links from making a site's Proto123 fetch arbitrary third-party URLs.
- **Strict package reading**: Packages whose media-type entry is missing, not first, compressed, or wrong are rejected, as ODF 1.3 Part 2 requires and `docs/odf-conformance.md` §8 lists. Files from compliant suites meet these rules.
- **Limits**: The defaults in FR-030 cover realistic personal and small-business workbooks and keep browser memory bounded. They may be tuned in the plan and are documented in `docs/odf-conformance.md`.
- **Date display**: `DD-MMM-YY` fits the default 9-character column. Wider or localized formats come with number format masks.
- **Column widths** from files are kept for round-trip fidelity only. Showing them on screen needs per-column widths in the layout, which comes with column-width dragging in Spec 003.
- **CSV encoding**: Only UTF-8 is accepted. Other encodings are rejected with a message instead of being guessed, which could corrupt text silently.
- **Native HTTP client and TLS**: The native app needs an HTTP(S) client. The plan chooses one that meets the dependency and license rules in `AGENTS.md` (rules 10 and 27). It is scoped to `proto123-term` and stays out of the shared core and the WebAssembly build.
- **Native push authentication**: An optional bearer token from an environment variable covers simple authenticated endpoints without putting secrets in command lines or files. Richer authentication is deferred.
- **`.xlsx` source of truth**: The reader is written from the public ECMA-376 / ISO/IEC 29500 specification. Its fixtures are hand-authored from that specification (or produced by our own tooling) and recorded in `ATTRIBUTION.md`, following the clean-room rules in `AGENTS.md` (rules 24 and 25).
- **`.xlsx` dates and times**: A number counts as a date or time when its number format is a built-in date or time format, or a custom format whose code contains day, month, year, hour, or second fields outside quoted text. A format with day, month, or year fields is a date (or date-time). A format with only hour, minute, or second fields, including elapsed-time brackets such as `[h]`, is a time. Ambiguous formats load as numbers and are reported.
- **Mixed-type comparison order** (Number < Text < Boolean) is the common convention among spreadsheet tools. OpenFormula leaves some of it to the implementation, so it is recorded in `docs/odf-conformance.md` §5.
- **Reference operators deferred**: Intersection and union are rare in practice, and showing them in the formula bar needs notation that does not clash with the `Sheet!A1` form (FR-003). They are kept as protected formulas (FR-054) until a later spec.
- **Browsers and terminals**: The same as Spec 001.
