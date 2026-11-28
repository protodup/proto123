# Research: Workbook Files, Multiple Sheets, and Remote Loading (Spec 002)

Phase 0 output. Every open question from the Technical Context is resolved here. Crate versions, features, and licences were checked against crates.io on 2026-11-26 by resolving scratch crates with `cargo tree` and `cargo metadata` (toolchain 1.99.1). No spreadsheet product source code was read. The `.ods` rules come from OASIS ODF 1.3 Parts 2–4, the `.xlsx` rules from ECMA-376 / ISO/IEC 29500 (transitional), and the CSV rules from RFC 4180 (AGENTS.md rule 24).

---

## R1 — Scope change found during planning: CSV export withdrawn

- **Decision**: CSV and TSV are import-only. `File → Export`, FR-018, and FR-033 are withdrawn. User Story 5 covers import only, and SC-011 measures import classification. The spec, its checklist, and its Clarifications were updated in the same change.
- **Rationale**: Constitution Principle IV says "Every file generated or exported MUST be a valid ODS document … output is always ODS". `AGENTS.md` rule 16 says "`.xlsx` and `.csv` are import-only formats". The operator chose to drop export rather than amend the constitution (2026-11-26).
- **Alternatives**: Amend the constitution to v1.3.0 and AGENTS rule 16 to allow a one-sheet data-exchange export. The operator declined; it can come back later as its own amendment and spec.

## R2 — ZIP container: a small in-house reader and writer, not the `zip` crate

- **Decision**: A new L3 crate, `proto123-package`, owns the ZIP container (read and write) and the guarded XML reader (R4). It supports only what ODF and OOXML packages need: STORED and DEFLATE entries; the central directory as the source of truth; data descriptors; ZIP64 end records and extra fields when their values fit the limits; and CRC-32 checks on read. It rejects other compression methods, encrypted entries (flag bit 0), multi-disk archives, duplicate names, entries that overlap or point outside the input, and more than 4,096 entries. DEFLATE uses `miniz_oxide` 0.9 (MIT OR Zlib OR Apache-2.0, pure Rust) with streaming inflate, so the decompression budget is counted per output chunk and reading stops at the budget. CRC-32 uses `crc32fast` 1.5 (MIT OR Apache-2.0, `default-features = false`).
- **Rationale**: `zip` 9.8.2 with `default-features = false, features = ["deflate-flate2"]` still pulls in `getrandom` 0.4, and on `wasm32-unknown-unknown` that pulls in `wasm-bindgen`. That breaks the layer rule (no `wasm-bindgen` below L5, `xtask layers`) and needs a JS randomness backend. It also adds `indexmap`, `typed-path`, `zeroize`, and `constant_time_eq`, which an `.ods` codec does not need. The constitution allows "a custom `zip` + `quick-xml` reader/writer". Owning the container also gives exact control over the ODF write rules (FR-023: `mimetype` first, STORED, no extra fields) and byte-identical output on both targets (FR-028). About 400 lines, all of it driven by the hostile corpus (FR-047) and the `panic_hunt` sweep.
- **Writer determinism**: fixed entry order (`mimetype`, `META-INF/manifest.xml`, `meta.xml`, `styles.xml`, `content.xml`); DOS timestamps taken from the host-supplied save time; DEFLATE at fixed level 6; no extra fields, no comments, no data descriptors; UTF-8 names (flag bit 11) only on non-ASCII names. `miniz_oxide` is pure Rust, uses no SIMD in its encoder, and gives the same bytes on both targets.
- **Alternatives**: `zip` crate (rejected above). `flate2` on top of `miniz_oxide` (rejected: an extra layer with no benefit; `xtask` keeps using `flate2` for the gzip size report). STORED-only output with no DEFLATE (rejected: a 100,000-cell `content.xml` is about 10 MB uncompressed, and the encoder costs about 30 KB of WebAssembly).

## R3 — Why a new crate instead of a module in `proto123-ods`

- **Decision**: `proto123-package` (L3) holds the shared ZIP and XML guards. `proto123-ods` and `proto123-xlsx` depend on it. `xtask/src/layers.rs` and the `AGENTS.md` workspace layout list get the new L3 entry in the same PR.
- **Rationale**: Both package readers need the same budgets, depth cap, and DTD refusal (FR-030, FR-057). Putting them in `proto123-ods` would force the `.xlsx` reader to depend on the `.ods` codec, which hides who owns what. One crate means one hostile-input surface to sweep.
- **Alternatives**: A same-layer edge `proto123-xlsx → proto123-ods` (allowed by the Spec 001 layer refinement, but misleading), or a copy in each codec (rejected: the guards would drift apart).

## R4 — XML: `quick-xml` reader with our own guards; hand-written writer

- **Decision**: Reading uses `quick-xml` 0.42 (MIT, `default-features = false`, depends only on `memchr`) through a `GuardedReader` in `proto123-package`. It: tracks element depth and fails at 129; returns an error on any `DOCTYPE` (so no internal or external entity can be declared, let alone expanded); accepts only the five predefined entities and numeric character references (and rejects references to non-characters and surrogates); requires UTF-8 (a UTF-16 byte-order mark or an `encoding=` other than UTF-8 is "unsupported encoding"); and caps each attribute value and text run at the part's remaining budget. Namespaces are resolved by URI with `quick-xml`'s `NsReader`, never by prefix, so files that use other prefixes for the ODF namespaces still read. Writing is a small deterministic string builder (fixed attribute order, `quick_xml::escape::escape` for text and attribute values, `\n` and `\t` in attribute values written as character references). Writing is not streamed: the parts are built in memory, which is bounded by the populated-cell limit.
- **Rationale**: `quick-xml` is the de facto pull parser, has no DTD or entity expansion, and works on `wasm32-unknown-unknown`. The guards make the constitution's hostile-input limits explicit and testable.
- **Alternatives**: `roxmltree` and `xmlparser` (DOM, so memory scales with document size), `quick-xml`'s writer (works, but a string builder makes attribute order and escaping obvious in review).

## R5 — Dates and times: `chrono` with no default features

- **Decision**: `chrono` 0.4.45 (MIT OR Apache-2.0) with `default-features = false, features = ["alloc"]`, a dependency of `proto123-value` (L0). It handles ISO 8601 date and date-time parsing and printing, serial ↔ date conversion against the ODF null date `1899-12-30`, the English `DD-MMM-YY` display, DOS timestamps for ZIP entries, and the `.xlsx` 1900/1904 offsets (R14). Time values (ODF `time`, durations) are stored as a fraction of a day (`f64`). The ISO 8601 duration text (`PT12H30M15.5S`, optional leading `-`) is parsed and printed by a small function: it is plain h/m/s arithmetic, not calendar math. A duration with year or month fields is rejected as corrupt, because its length in days depends on a calendar; a day field counts as 24 hours.
- **Rationale**: AGENTS rule 12 requires `chrono` for calendar math. Without the `clock` and `wasmbind` features it has no `wasm-bindgen`, `js-sys`, or OS clock dependency (checked with `cargo tree --target wasm32-unknown-unknown`: only `num-traits`), so the core stays free of clock calls (FR-027).
- **Alternatives**: `time` crate (rule 12 names `chrono`); hand-written calendar math (forbidden).

## R6 — Native HTTP client: `ureq` 3 with rustls, ring, and the platform verifier

- **Decision**: `apps/proto123-term` only: `ureq` 3.5 with `default-features = false, features = ["rustls-no-provider", "platform-verifier"]`, plus `rustls` 0.23 with `default-features = false, features = ["ring", "std", "tls12"]`, installed as the process crypto provider at startup. A request runs on a worker thread with a 30-second global timeout (FR-035), at most 10 redirects, and a body read limit of 64 MiB + 1 byte (more than 64 MiB is `too_large`). Push sends `Content-Type: application/vnd.oasis.opendocument.spreadsheet`, `Content-Disposition: attachment; filename="<name>.ods"` (RFC 6266 quoting), and `Authorization: Bearer <token>` only when `--push-token-env` names a set variable.
- **Licences** (`cargo metadata`, native targets): `ureq`, `ureq-proto`, `http`, `httparse`, `base64`, `log`, `percent-encoding`, `utf8-zero`, `rustls-platform-verifier`, `rustls-native-certs`, `openssl-probe`, `security-framework`, `windows-sys`: MIT OR Apache-2.0; `rustls`: Apache-2.0 OR ISC OR MIT; `rustls-webpki`, `untrusted`: ISC; `ring`: Apache-2.0 AND ISC; `subtle`: BSD-3-Clause; `bytes`, `schannel`: MIT. All are on the approved list (AGENTS rule 27).
- **Avoided**: `ureq`'s default `rustls` feature enables `webpki-roots`, licensed CDLA-Permissive-2.0, which is **not** on the approved list. `rustls-platform-verifier` lists `webpki-root-certs` (also CDLA) only for `cfg(target_arch = "wasm32")` and as a dev-dependency. `proto123-term` is never built for wasm32, so it is never compiled. It still appears in `Cargo.lock`; the PR description notes this. The `aws-lc-rs` provider is avoided (it needs CMake and NASM).
- **Rationale**: Constitution Principle V requires remote loading and an opt-in `PUT`/`POST` hook on the native target. `ureq` is blocking and needs no async runtime, which suits a terminal event loop that polls a channel. Using the OS trust store means no bundled CA list and no CDLA licence.
- **Cost**: `ring` needs a C compiler when building the native target. The CI runners for Linux, macOS, and Windows have one. The Docker image builds only the web target and is unaffected. Expected native binary growth is about 1.5–2.5 MB; measured and reported in the PR (constitution Principle I, "native binary MUST avoid heavy runtimes").
- **Alternatives**: `reqwest` (needs `tokio`, much heavier); `minreq` (smaller TLS story, less maintained); running `curl` as a subprocess (platform-dependent, error types lost); HTTP without TLS (most real URLs are `https`).

## R7 — Host I/O protocol: effects out, results in as commands

- **Decision**: The engine never does I/O. A command that needs the outside world queues an **intent**. The host drains intents with `Session::take_effects(now: UtcMillis) -> Vec<Effect>` right after each dispatch, in the same event handler. Draining turns intents into concrete `Effect`s; this is where `.ods` bytes are built, stamped with the host's `now` (FR-027). Results come back as registered commands (`io.loaded`, `io.failed`, `io.written`, `io.pushed`, `io.pickerCancelled`). Every in-flight request carries a `token: u64`; results with a stale or cancelled token are ignored. The full protocol is in [contracts/host-io.md](contracts/host-io.md).
- **Rationale**: This keeps rule 14 (every state change through a `CommandId`) and Principle II (no I/O in the core). Both targets share one protocol. The shared scenario suite (FR-050) can serve effects from an in-memory fake host. Building bytes at drain time with a host-supplied clock keeps the core clock-free and makes equal inputs give equal bytes (FR-028). The bytes still reflect the state at the moment of the command, because no other command runs between dispatch and drain ("a push captures the bytes when it starts", FR-039).
- **Alternatives**: A host-supplied trait object called during dispatch (`dyn FileSystem`): rejected, because the web's I/O is asynchronous, so the trait would need async or callbacks inside the core. A clock command before every input batch: rejected as noisy. Passing `t_ms` plus a startup epoch: rejected, because `Session` does not see raw event timestamps.

## R8 — Platform differences are explicit in the session

- **Decision**: `Session::new(theme, HostKind::{Web, Native})`. `HostKind` selects only the FR-051 differences: picker versus typed path for Open; `Download` versus `WriteFile` for Save (with overwrite confirmation on native only); relative URLs and the origin check on web only; `Quit` on native only; and the leave-page prompt on web versus confirmation on Quit on native. Startup configuration arrives as one command, `session.start(StartupConfig)`, from each host.
- **Rationale**: The differences are listed in one place and tested in one place. The hosts stay free of rules.

## R9 — URLs and same-origin policy live in the core

- **Decision**: A small `url` module in `proto123-engine` provides: parsing an absolute `http`/`https` URL into scheme, host, port, path, and query; RFC 3986 §5.2 resolution of a reference against the page URL (including dot-segment removal); the origin (scheme, lower-case ASCII host, port with defaults 80/443); percent-decoding of the `file` query parameter and of the last path segment (for the document name). A host with non-ASCII characters never matches the page origin (it is refused unless cross-origin files are allowed). The web host passes `location.href` and the raw `PROTO123_CONFIG` values to `session.start`. The core decides what to fetch, whether it is allowed, and the fetch mode: `same-origin` (the browser then also rejects cross-origin redirects) or `cors` when the page allows cross-origin files. The native app accepts only absolute `http`/`https` URLs.
- **Rationale**: FR-036 and FR-041 put policy, naming, and messages in the core. The `url` crate pulls in IDNA and Unicode tables (hundreds of KB of WebAssembly) for features this slice does not use.
- **Alternatives**: Resolving with the browser's `new URL()` in `host.js` (puts URL policy in JS and needs a round trip for typed URLs); the `url` crate (size).

## R10 — Workbook model: ordered sheets with stable ids; name-based formula references

- **Decision**: `Workbook { sheets: Vec<Worksheet>, next_id, meta }`, where `Worksheet { id: SheetId(u32), name, cells: Sheet, columns: ColumnRuns }`. `SheetId` is stable for the life of the session and is used as the graph and view key. Formula ASTs refer to sheets **by name** (`SheetRef { name, abs }`), compared ignoring case (`str::to_lowercase`). A rename rewrites every formula that names the sheet, through the existing `Formula::remap` machinery, as part of one undoable step. Resolution (name → `SheetId`, span → ordered ids) happens at graph-registration and evaluation time.
- **Rationale**: A `Formula` stays self-contained (its canonical text is the truth, it parses without a workbook, and Spec 001's `shifted`/`remap` keep working). Rename and undo reuse cell deltas. A reference to a missing sheet keeps its text and shows `#REF!` (FR-003). It starts working if a sheet with that name appears, which is what users expect after an Undo of a rename.
- **Alternatives**: Id-based references with printing through a name table. Rejected: every cached canonical string still has to be recomputed on rename (the same work), parsing would need workbook context, and protected or unresolved references would need a second representation anyway.

## R11 — Cross-sheet dependency graph

- **Decision**: Graph keys become `CellKey { sheet: SheetId, addr: CellAddr }`. Range dependents are stored per sheet. A range across sheets (FR-062) is expanded at registration into one range entry per covered sheet, in tab order. The graph also keeps `name_dependents: HashMap<FoldedName, HashSet<CellKey>>` for every formula that names a sheet, resolved or not. After any change to the sheet set (add, rename, or the undo of either), the formulas registered under the affected names are re-registered and recalculated with the existing dirty-subgraph pass. Cycle detection is unchanged (Kahn over `CellKey`s), so cycles through several sheets give `#CIRC!` (FR-004). Loading a file builds the graph in one pass and evaluates every formula once in topological order (`CalcBook::from_workbook`), instead of applying cells one by one.
- **Rationale**: This is the smallest extension of the Spec 001 graph that keeps "only dependents recalculate" across sheets and makes renames and missing sheets correct.

## R12 — Rename `CalcSheet` to `CalcBook` in its own step

- **Decision**: The first `proto123-calc` task is a pure rename (`CalcSheet` → `CalcBook`, `SheetSource` → `BookSource`) with no behavior change, in its own commit, before multi-sheet behavior lands.
- **Rationale**: AGENTS rule 8 (moves and renames reviewed separately). After this slice the type holds a workbook, so the old name would mislead.

## R13 — Value types: one `Typed` number variant owned by `proto123-value`

- **Decision**: `Value` gains `Typed(TypedNumber)` with `TypedNumber { kind: NumKind, value: f64 }` and `NumKind = Percent | Currency(Option<CurrencyCode>) | Date | DateTime | Time`. `CellContent` gains `Bool(bool)`, `Typed(TypedNumber)`, and `Protected(ProtectedFormula)`. Arithmetic, comparisons, and aggregates treat `Typed` as its number. Display (FR-034), the formula-bar text, and the control-line tag come from `NumKind`. A formula result that reads a typed cell is a plain Number: number format masks are deferred, so `=A1` of a date shows the serial number (documented in `docs/odf-conformance.md` §3).
- **Error constants**: An `.xlsx` cell of type `e` and an untranslatable `.xlsx` formula with no stored result are stored as a formula with an error literal (`=#DIV/0!`, `=#NAME?`). That needs no new content variant and round-trips through `.ods` unchanged. Error tokens with no Proto123 equivalent (`#N/A`, `#NUM!`, `#NULL!`, `#GETTING_DATA`) map to `#VALUE!` (FR-055).
- **Rationale**: One owner for typed-number semantics and display. No change to `ErrorKind`.
- **Alternatives**: Separate `Value::Date`, `Value::Percent`, and so on (five near-duplicate match arms everywhere); adding `#N/A`/`#NUM!` to `ErrorKind` (out of scope, and the spec allows `#VALUE!`).

## R14 — `.xlsx` date systems

- **Decision**: Internal serials always use the ODF null date `1899-12-30`. 1900 system: a stored serial `s ≥ 61` is the same internal serial; `1 ≤ s < 60` maps to `s + 1` (the format counts a non-existent `1900-02-29` as serial 60); `s = 60` loads as a plain Number and is reported under "number formats". 1904 system (`workbookPr/@date1904`): internal serial = `s + (1904-01-01 − 1899-12-30)` in days, computed with `chrono` (no hard-coded `1462`). Times are the fractional part, unchanged.
- **Rationale**: US8 scenario 5: dates show the same calendar days as in the source.

## R15 — Formula language extensions and the two input flavours

- **Decision**: One lexer and Pratt parser with a `Flavour` switch:
  - `Flavour::Canonical` (typed entry, formula bar, CSV `=` fields): the Spec 001 grammar plus string literals, `&`, comparisons, postfix `%`, zero-argument calls, dotted function names, and sheet prefixes `Name!`, `'Quoted Name'!`, `$Name!`, `First:Last!`.
  - `Flavour::Xlsx`: the same grammar plus `_xlfn.`/`_xlws.`/`_xludf.` prefixes removed from function names, and a quoted span `'Jan:Mar'!B2` read as a range across sheets (`:` cannot occur in sheet names in that format).
  - OpenFormula is a separate small parser and printer (`openformula.rs`) over the same AST: bracketed references `[.A1]`, `[$Sheet2.A1]`, `['Costs 2026'.B2]`, `[.A1:.B10]`, `[Sheet1.A1:Sheet3.B10]`, `;` as the argument separator, `[.#REF!]` read as the error literal. Anything outside the language (`~` union, `!` intersection, `{…}` inline arrays, bare identifiers that are not function calls, whole-column and whole-row references `[.A:.A]` and `[.1:.1]`, and references to other documents `['file:…'#$Sheet1.A1]`) returns `Unsupported`, and the reader stores the cell as a `ProtectedFormula` (FR-054).
  - Binding powers (FR-052, loosest first): comparisons 2, `&` 5, `+ -` 10, `* /` 20, `^` 30, postfix `%` 35, prefix `- +` 40. All binary operators are left-associative.
  - The `&` length check (FR-063) adds the code-point lengths of both operands' text forms and returns `#VALUE!` before allocating the result.
- **Rationale**: The canonical UI syntax is already close to the `.xlsx` syntax (A1 references, `,` separators), so one parser serves both. Only the OpenFormula reference syntax differs enough to need its own small parser. Full grammar: [contracts/formula-grammar.md](contracts/formula-grammar.md).
- **Sheet-name quoting** in canonical text: a name is printed bare only if it is an ASCII identifier (`[A-Za-z_][A-Za-z0-9_.]*`), is not reference-shaped (`A1`, `XFE1`), and is not `TRUE` or `FALSE`. Otherwise it is single-quoted with `'` doubled. On input, unquoted names may use any Unicode letters and digits, because the `.xlsx` format writes non-ASCII names unquoted.

## R16 — Label alignment prefixes and round-trip equality

- **Decision**: `.ods` has no place for the alignment prefix the user typed (Spec 001 FR-005). The writer stores the label text and its alignment (a paragraph-alignment cell style, only for right and center; left is the default). On read, the prefix is rebuilt canonically: right → `"`, center → `^`, left → `'` only when the text would not otherwise be read as a label (it would classify as a number or formula, or starts with a prefix character), else none. For FR-029 and SC-001, labels are equal when text and alignment are equal. The conformance comparator uses `CellContent::same_content` for that.
- **Rationale**: This keeps Spec 001's typed-prefix display while saving a valid ODF file. The only visible loss is an unneeded `'` on plain left-aligned text, which reloads without it.
- **Alternatives**: A Proto123-specific attribute in a private namespace (other suites would drop it on their next save); dropping stored prefixes from Spec 001 (changes shipped behavior).

## R17 — Multi-paragraph text

- **Decision**: On read, `<text:p>` boundaries and `<text:line-break/>` both become `\n`, `<text:tab/>` becomes `\t`, and `<text:s text:c="n"/>` becomes `n` spaces. Text inside spans and links is kept, and their formatting is reported as "rich text formatting". On write, each `\n` starts a new `<text:p>`; tabs and runs of two or more spaces (and leading spaces) use `<text:tab/>` and `<text:s/>`. The grid draws text on one line, replacing control characters with spaces.
- **Rationale**: The text value (what formulas and CSV see) is preserved exactly. Only the distinction between a paragraph break and a line break is lost, and both mean "new line" in a cell.

## R18 — Format detection and unsupported packages

- **Decision**: Detection lives in `proto123-engine::files` and looks at content first (FR-032). Bytes starting `PK\x03\x04` or `PK\x05\x06` are opened as a package: a `mimetype` entry → ODF (spreadsheet media type → `.ods`; other ODF types → "another kind of ODF document"); `[Content_Types].xml` → OOXML, classified by the main part's content type (`…sheet.main+xml` → `.xlsx`; `…sheet.macroEnabled.main+xml` → macro-enabled; `…sheet.binary.macroEnabled.main` → binary workbook) and by namespace (`http://purl.oclc.org/ooxml/…` → strict conformance); any other ZIP → "unsupported package". Bytes starting with the compound-file signature `D0 CF 11 E0 A1 B1 1A E1` are rejected: as an encrypted workbook if the UTF-16LE string `EncryptedPackage` occurs in the file, else as a legacy binary spreadsheet. Anything else is checked by extension: `.ods`, `.ots`, `.odt`, `.xlsx`, `.xlsm`, `.xlsb`, or `.xls` → rejected as "not a valid package" (`NotZip`), because content that claims a package format and is not a package is corrupt. Every other extension (`.csv`, `.tsv`, `.tab`, `.txt`, none, unknown) → CSV or TSV.
- **Rationale**: Every such file is rejected either way. The substring check only picks the message (FR-058) and avoids a compound-file directory parser, which would be another hostile-input surface.

## R19 — Content the slice does not model (FR-022)

- **Decision**: Each reader collects a `LeftOut` set of kinds, reported once in the load warning: `number formats`, `cell formatting`, `rich text formatting`, `merged cells`, `comments`, `drawings and charts`, `hidden rows, columns, or sheets`, `row heights`, `named ranges`, `other sheet content` (validation, conditional formatting, protection, filters, print ranges, links), `calculation settings` (a null date other than `1899-12-30`), and for `.xlsx` `column widths` and `chart or dialog sheets`. The exact triggers, chosen so a plain file from an ODF suite produces no false warning (for example, optimal row heights and the default styles are not reported), are in [contracts/ods-mapping.md](contracts/ods-mapping.md) §5 and [contracts/xlsx-import.md](contracts/xlsx-import.md) §6.

## R20 — Read limits

- **Decision**: `ReadLimits` (in `proto123-package`, used by all three readers): input 64 MiB; decompressed total of parts read 256 MiB; XML depth 128; ZIP entries 4,096; sheets 256; populated cells 1,000,000 per workbook; text 32,767 code points; grid bounds from `proto123-coord`. A non-empty repeat is checked against the cell limit **before** cells are created. Empty repeats past the grid edge are counted as skipped columns and rows and never allocated. The defaults are documented in `docs/odf-conformance.md` §7, which this slice corrects (its "64 MiB per entry" becomes the FR-030 values).

## R21 — Conformance tooling and fixture provenance

- **Decision**: Fixtures are built from reviewable text sources. `corpus/src/<fixture>/` holds the hand-written XML parts (and for hostile cases a `build.txt` naming the deviation, such as `mimetype-method = deflate`). `cargo xtask corpus` builds the committed binaries in `corpus/valid/` and `corpus/hostile/` with a test-only package builder in `proto123-testkit` that can produce deliberately broken archives. `cargo xtask ods-conformance` checks that the committed binaries match a fresh build, then runs every check in FR-046. CSV/TSV fixtures are plain text and need no build. The ODF package validator lives in `proto123-testkit::odf` (AGENTS: testkit holds "ODF package structural validators"). `xtask` gets a normal dependency on `proto123-testkit`, so the layer rule changes to "Support may be a normal dependency of Tooling only". Contract: [contracts/corpus-and-xtask.md](contracts/corpus-and-xtask.md).
- **Rationale**: FR-048 needs clean-room provenance that a reviewer can check. A binary file of unknown origin cannot be checked; a text source plus a deterministic build can. Decompression bombs stay small on disk, because they are compressed.
- **Alternatives**: Binary-only fixtures (provenance hard to verify); building fixtures only in memory (manual checks in other suites need real files).

## R22 — WebAssembly size

- **Baseline** (measured 2026-11-26 with `cargo xtask wasm` on `main` at `bb6a5f4`, before any change): `dist/proto123-wasm-…_bg.wasm` is 357,050 bytes raw and 167,304 bytes gzip (level 9). The native `proto123-term` release binary (`cargo build --release -p proto123-term`) is 1,235,560 bytes. The final task measures again (SC-010).
- **After Spec 002, with `.xlsx` removed** (T132 re-measured 2026-11-28 with `cargo xtask wasm`, `release-wasm` profile): `dist/proto123-wasm-…_bg.wasm` is 677,079 bytes raw (+320,029 over the baseline) and 312,296 bytes gzip level 9 (+144,992 over the baseline, about 141.6 KiB). **This is within the +150 KiB ceiling**, with about 8.6 KB to spare.
  - **History.** With `.xlsx` support the build was 713,009 B raw and 326,352 B gzip (+159,048 B, about 155 KiB, 5 KB over the ceiling). Removing `.xlsx` (`proto123-xlsx`, its formula dialect, and its detection) took 14,056 B off the gzip. The ceiling decision that this note once asked for is no longer needed.
  - **What remains.** The codecs the browser must read and write without a server (Principles IV and V): `miniz_oxide` inflate and deflate for `.ods` packages, `quick-xml` for the ODF parts, `chrono` (`NaiveDate`/`NaiveDateTime` only) for date serials, the `.ods` and CSV readers and writers with their limit checks, and the formula extensions (strings, `&`, comparisons, `%`) with the typed-value model.
  - **Attribution.** `twiggy 0.8.0` (`twiggy top -n 30`) on the release-wasm build is anonymous, because the build strips function names and the wasm optimiser removes them in the pipeline even with an environment override. The per-crate split is therefore estimated, not measured. The top items are `code[58]` (about 42 KB), `data[70]` (27 KB), `code[90]` (22 KB), and `data[82]` (20 KB), and the top 30 are about 40% of the file.
- **Expected increase**: roughly +200–300 KB raw, +80–120 KB gzip: `miniz_oxide` inflate and deflate, `quick-xml`, `chrono` (`NaiveDate` only), and the three codecs. No change is expected from the URL module or the formula extensions. The plan accepts up to **+150 KiB gzip**. A larger increase must be explained in the PR (for example, with `twiggy top`) before merge.
- **Justification**: Constitution Principle IV (`.ods` is the native format) requires the `.ods` codec in the browser, and Principle V (`.csv` input on the web) requires the CSV reader. There is no server to do it. The Principle V `.xlsx` requirement is not met after the 2026-11-28 scope change; the constitution still names it and needs an amendment.

## R23 — Native event loop with background I/O

- **Decision**: `proto123-term` blocks on `crossterm::event::read()` when no I/O is pending, as today. While a fetch or push is pending, it alternates `event::poll(50 ms)` with `mpsc::Receiver::try_recv()` for worker results. Local reads and writes run synchronously on the main thread (they are fast and local). A save writes to `<name>.proto123-tmp-<pid>` in the target directory, calls `sync_all`, then renames over the target, so a failed save never leaves a partial file in place of an existing one (FR-021). `Esc` while a fetch is pending marks the token cancelled. The worker finishes or times out in the background, and its result is dropped.
- **Rationale**: No async runtime. The 30-second timeout bounds every worker.

## R24 — Web host additions

- **Decision**: `web/host.js` grows by about 120 lines and stays rule-free: it reads `window.PROTO123_CONFIG` and `location.href` once and passes them to `start`; it calls `preventDefault()` only when a reply says the key was consumed (FR-042); it executes drained effects (`<input type="file">` click within the same event, `fetch` with the core-given mode and `AbortController`, a streaming size cap from the core-given limit, `Blob` + `<a download>`, awaiting `onSaveOds`, and toggling a `beforeunload` listener); and it forwards results through `io_*` exports. `index.html` gains one hidden `<input type="file" accept=".ods,.xlsx,.csv,.tsv,.tab">`, which holds no cell content (constitution gate 1). Contract: [contracts/wasm-bridge.md](contracts/wasm-bridge.md).
- **Picker cancel**: Opening the picker creates no pending state in the core. Only the latest picker token is accepted. A browser that never fires `cancel` therefore cannot block later loads.

## R25 — Status messages with parameters

- **Decision**: `Status` gains `args: StatusArgs` (optional `name`, `sheet`, `count`, `total`, `limit`, `line`, `kinds`, `code`, `detail`) filled into `{…}` placeholders of catalog strings. `kinds` is built from catalog keys joined with ", ". `detail` holds only text Proto123 controls (a file name, an ODF part name) or the page's own push-callback message, cut to 200 characters with control characters removed. Network and file-system errors are typed codes, never raw OS or library strings, so URLs with credentials and tokens cannot leak into the status bar or live region (FR-040).

## R26 — Not done in this slice

- `cargo xtask parity` (listed in AGENTS.md checks) still does not exist. `docs/parity-checklist.md` is updated by hand, as in Spec 001. A generator is separate tooling work.
- `proto123-cli` stays deferred (spec Out of scope). AGENTS rule 19 (path roots) therefore has nothing to apply to yet.
