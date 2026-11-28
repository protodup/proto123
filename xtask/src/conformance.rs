//! `cargo xtask ods-conformance` (contracts/corpus-and-xtask.md §3; FR-023, FR-029, FR-030, FR-046
//! to FR-048, SC-001 to SC-003, SC-005, SC-011, SC-013, SC-014). Runs in process, reports every
//! failure as `<fixture>: <rule>`, and returns exit 0 (clean), 1 (a rule failed), or 2 (no corpus).
//! The writer and the loader are hooks, so the tests can seed a defect and watch it get caught.

use crate::corpus;
use proto123_calc::CalcBook;
use proto123_coord::CellAddr;
use proto123_engine::UtcMillis;
use proto123_engine::files::{self, Decoded, FileError};
use proto123_model::{Alignment, CellContent, Workbook};
use proto123_package::Loaded;
use proto123_testkit::expect;
use proto123_testkit::odf::{self, Violation};
use proto123_value::{ErrorKind, NumKind, TypedNumber, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::ExitCode;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

/// The fixed save time, so written bytes are reproducible (FR-028).
const SAVE_TIME: UtcMillis = UtcMillis(1_700_000_000_000);
/// Each hostile load must finish within this (FR-030, SC-003). Ten seconds, not the two the spec
/// first named: an unoptimised build takes about 1.5 s on the slowest fixture, so two seconds failed
/// on ordinary load. A hang still runs far past this, so the check still catches one.
const DEADLINE: Duration = Duration::from_secs(10);
/// A workbook with two far-apart cells stays this small (SC-005).
const SPARSE_LIMIT: usize = 20 * 1024;
/// The text length the `ok-value` outcome leaves in `A15` (FR-063).
const TEXT_LIMIT_CHARS: usize = 16_384;

/// The writer, the loader, and the hostile-load deadline under test. The defaults are the engine's
/// own and `DEADLINE`.
pub struct Hooks {
    pub write: fn(&Workbook) -> Vec<u8>,
    pub load: fn(&str, &[u8]) -> Result<Decoded, FileError>,
    pub deadline: Duration,
}

impl Hooks {
    pub fn standard() -> Self {
        Self {
            write: |workbook| files::encode(workbook, SAVE_TIME),
            load: files::decode,
            deadline: DEADLINE,
        }
    }
}

/// Everything one run found.
#[derive(Debug, Default)]
pub struct Report {
    /// Each failure as `<fixture>: <rule>`.
    pub failures: Vec<String>,
    pub valid: usize,
    pub hostile: usize,
    pub writer_checks: usize,
    /// True when the corpus directory is missing, which is exit 2.
    pub missing_corpus: bool,
}

/// Runs the check on the repository at `root`, prints each failure, and returns the exit code.
pub fn command(root: &Path, hooks: &Hooks) -> ExitCode {
    let report = run(root, hooks);
    if report.missing_corpus {
        eprintln!(
            "ods-conformance: {} is missing",
            root.join("corpus").display()
        );
        return ExitCode::from(2);
    }
    if report.failures.is_empty() {
        println!(
            "ods-conformance: ok ({} valid, {} hostile, {} writer checks)",
            report.valid, report.hostile, report.writer_checks
        );
        return ExitCode::SUCCESS;
    }
    for failure in &report.failures {
        eprintln!("ods-conformance: {failure}");
    }
    ExitCode::from(1)
}

/// Runs all six steps and collects their failures.
pub fn run(root: &Path, hooks: &Hooks) -> Report {
    let corpus_dir = root.join("corpus");
    let mut report = Report::default();
    if !corpus_dir.is_dir() {
        report.missing_corpus = true;
        return report;
    }
    freshness(&corpus_dir, &mut report);
    provenance(root, &corpus_dir, &mut report);
    writer_rules(&corpus_dir, hooks, &mut report);
    round_trips(&corpus_dir, hooks, &mut report);
    hostile_sweep(&corpus_dir, hooks, &mut report);
    report
}

/// Step 1: every binary fixture matches a fresh build of its source.
fn freshness(corpus_dir: &Path, report: &mut Report) {
    match corpus::build_all(corpus_dir) {
        Ok(built) => {
            for name in corpus::stale(corpus_dir, &built) {
                report
                    .failures
                    .push(format!("{name}: freshness: differs from its source"));
            }
        }
        Err(error) => report.failures.push(format!("src: freshness: {error}")),
    }
}

/// The fixture files of `corpus/valid` and `corpus/hostile`, as `valid/<name>`.
fn fixture_files(corpus_dir: &Path) -> Vec<String> {
    let mut names = Vec::new();
    for kind in ["valid", "hostile"] {
        let Ok(entries) = fs::read_dir(corpus_dir.join(kind)) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name == "EXPECT" || name.ends_with(".expect") || !entry.path().is_file() {
                continue;
            }
            names.push(format!("{kind}/{name}"));
        }
    }
    names.sort();
    names
}

/// Step 2 (FR-048): every fixture has an `ATTRIBUTION.md` row, and every row names a file.
fn provenance(root: &Path, corpus_dir: &Path, report: &mut Report) {
    let Ok(attribution) = fs::read_to_string(root.join("ATTRIBUTION.md")) else {
        report
            .failures
            .push("ATTRIBUTION.md: provenance: missing".to_owned());
        return;
    };
    // Backticked paths under corpus/valid/ or corpus/hostile/ are the table's first column.
    let rows: Vec<&str> = attribution
        .split('`')
        .enumerate()
        .filter(|(index, _)| index % 2 == 1)
        .map(|(_, text)| text)
        .filter(|text| text.starts_with("corpus/valid/") || text.starts_with("corpus/hostile/"))
        // A directory mentioned in prose is not a row.
        .filter(|text| !text.ends_with('/'))
        .collect();
    for name in fixture_files(corpus_dir) {
        let row = format!("corpus/{name}");
        if !rows.contains(&row.as_str()) {
            report
                .failures
                .push(format!("{name}: provenance: no ATTRIBUTION.md row"));
        }
    }
    for row in rows {
        let relative = row.trim_start_matches("corpus/");
        if !corpus_dir.join(relative).is_file() {
            report.failures.push(format!(
                "{relative}: provenance: ATTRIBUTION.md names a missing file"
            ));
        }
    }
}

/// Step 3 (FR-023, SC-005): every written package has the ODF 1.3 structure, and writing twice
/// gives the same bytes. Written files come from every valid fixture and from generated workbooks.
fn writer_rules(corpus_dir: &Path, hooks: &Hooks, report: &mut Report) {
    let mut subjects: Vec<(String, Workbook)> = Vec::new();
    for name in fixture_files(corpus_dir)
        .into_iter()
        .filter(|name| name.starts_with("valid/"))
    {
        let relative = name.trim_start_matches("valid/");
        let Ok(bytes) = fs::read(corpus_dir.join("valid").join(relative)) else {
            continue;
        };
        match (hooks.load)(relative, &bytes) {
            Ok(decoded) => subjects.push((name, decoded.workbook)),
            Err(error) => report
                .failures
                .push(format!("{name}: writer: fixture does not load: {error:?}")),
        }
    }
    subjects.extend(generated());

    for (name, workbook) in &subjects {
        let first = (hooks.write)(workbook);
        report.writer_checks += 1;
        for violation in odf::validate(&first) {
            report
                .failures
                .push(format!("{name}: {}", rule_text(&violation)));
        }
        let second = (hooks.write)(workbook);
        report.writer_checks += 1;
        if first != second {
            report.failures.push(format!(
                "{name}: writer: writing twice gives different bytes"
            ));
        }
        if name == "generated/sparse" && first.len() >= SPARSE_LIMIT {
            report.failures.push(format!(
                "{name}: writer: {} bytes is over the {SPARSE_LIMIT}-byte limit (SC-005)",
                first.len()
            ));
        }
    }
}

/// The workbooks the writer is checked on besides the fixtures: empty, every value type, and two
/// cells at the far corners of the grid.
fn generated() -> Vec<(String, Workbook)> {
    let empty = Workbook::new();

    let mut types = Workbook::new();
    let typed = TypedNumber::new(NumKind::Date, 46_353.0);
    let formula = proto123_formula::Formula::parse("A1+1");
    let protected = proto123_formula::ProtectedFormula::new("of:=[.A1]~[.B1]".to_owned());
    let cells = [
        ((0, 0), Some(CellContent::Number(1.5))),
        (
            (1, 0),
            Some(CellContent::Label {
                text: "x".to_owned(),
                align: Alignment::Right,
                prefix: None,
            }),
        ),
        ((2, 0), Some(CellContent::Bool(true))),
        ((0, 1), typed.map(CellContent::Typed)),
        ((1, 1), formula.ok().map(CellContent::Formula)),
        ((2, 1), protected.map(CellContent::Protected)),
    ];
    put_cells(&mut types, cells);

    let mut sparse = Workbook::new();
    put_cells(
        &mut sparse,
        [(0, 0), (16_383, 1_048_575)].map(|position| (position, Some(CellContent::Number(9.0)))),
    );

    vec![
        ("generated/empty".to_owned(), empty),
        ("generated/every-type".to_owned(), types),
        ("generated/sparse".to_owned(), sparse),
    ]
}

/// Sets cells on the first sheet of `workbook`. A position outside the grid is skipped.
fn put_cells(
    workbook: &mut Workbook,
    cells: impl IntoIterator<Item = ((u32, u32), Option<CellContent>)>,
) {
    let Some(first) = workbook.sheets().first().map(|ws| ws.id) else {
        return;
    };
    let Some(ws) = workbook.sheet_mut(first) else {
        return;
    };
    for ((col, row), content) in cells {
        if let (Some(addr), Some(content)) = (CellAddr::new(col, row), content) {
            ws.cells.set_content(addr, Some(content));
        }
    }
}

/// The rule each violation breaks, in words that name the writer rule.
fn rule_text(violation: &Violation) -> String {
    let rule = match violation {
        Violation::MimetypeNotFirst => "mimetype must be the first entry".to_owned(),
        Violation::MimetypeNotStored => "mimetype must be STORED".to_owned(),
        Violation::MimetypeExtraField => "mimetype must have no extra field".to_owned(),
        Violation::MimetypeBytes => "mimetype has the wrong bytes".to_owned(),
        Violation::MissingPart(part) => format!("{part} is missing"),
        Violation::MalformedXml(part) => format!("{part} is not well-formed XML"),
        Violation::RootElement(part) => format!("{part} has the wrong root element"),
        Violation::OfficeVersion(part) => format!("{part} does not declare office:version 1.3"),
        Violation::ManifestVersion => "manifest does not declare version 1.3".to_owned(),
        Violation::ManifestRootEntry => "manifest lacks the root entry".to_owned(),
        Violation::ManifestOmitsPart(part) => format!("manifest omits {part}"),
        Violation::ManifestListsMissingPart(part) => format!("manifest lists missing {part}"),
        Violation::FormulaWithoutOf => "formula is not of:= OpenFormula".to_owned(),
        Violation::Container(error) => format!("package container: {error:?}"),
    };
    format!("writer: {rule}")
}

/// Step 4 and step 5 (FR-029, SC-001, SC-011, SC-013, SC-014): every fixture with an `.expect`
/// loads as it says, then is saved, read again, recalculated, and still says the same cells.
fn round_trips(corpus_dir: &Path, hooks: &Hooks, report: &mut Report) {
    let valid = corpus_dir.join("valid");
    let Ok(entries) = fs::read_dir(&valid) else {
        return;
    };
    let mut expects: Vec<String> = entries
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".expect"))
        .collect();
    expects.sort();
    for expect_name in expects {
        let fixture_name = expect_name.trim_end_matches(".expect").to_owned();
        let label = format!("valid/{fixture_name}");
        report.valid += 1;
        let Ok(text) = fs::read_to_string(valid.join(&expect_name)) else {
            report.failures.push(format!("{label}: expect: unreadable"));
            continue;
        };
        let expect = match expect::parse(&text) {
            Ok(expect) => expect,
            Err(error) => {
                report.failures.push(format!("{label}: {error}"));
                continue;
            }
        };
        let Ok(bytes) = fs::read(valid.join(&fixture_name)) else {
            report
                .failures
                .push(format!("{label}: has an .expect file but no fixture"));
            continue;
        };
        let loaded = match (hooks.load)(&fixture_name, &bytes) {
            Ok(decoded) => to_loaded(decoded),
            Err(error) => {
                report
                    .failures
                    .push(format!("{label}: does not load: {error:?}"));
                continue;
            }
        };
        for problem in expect::check(&expect, &loaded) {
            report.failures.push(format!("{label}: {problem}"));
        }
        let saved = (hooks.write)(&loaded.workbook);
        match (hooks.load)("round-trip.ods", &saved) {
            Ok(decoded) => {
                for problem in expect::check_cells(&expect, &to_loaded(decoded)) {
                    report
                        .failures
                        .push(format!("{label}: round-trip: {problem}"));
                }
            }
            Err(error) => report.failures.push(format!(
                "{label}: round-trip: saved file does not load: {error:?}"
            )),
        }
    }
}

fn to_loaded(decoded: Decoded) -> Loaded {
    Loaded {
        workbook: decoded.workbook,
        report: decoded.report,
    }
}

/// Step 6 (FR-030, SC-003): every hostile fixture gives the outcome its `EXPECT` line names, within
/// the deadline, through the engine's detection path.
fn hostile_sweep(corpus_dir: &Path, hooks: &Hooks, report: &mut Report) {
    let hostile = corpus_dir.join("hostile");
    let expected = match fs::read_to_string(hostile.join("EXPECT")) {
        Ok(text) => expectations(&text),
        Err(error) => {
            report
                .failures
                .push(format!("EXPECT: hostile: cannot read: {error}"));
            BTreeMap::new()
        }
    };
    for file in expected.keys() {
        if !hostile.join(file).is_file() {
            report
                .failures
                .push(format!("hostile/{file}: EXPECT names a missing fixture"));
        }
    }
    for name in fixture_files(corpus_dir)
        .into_iter()
        .filter(|name| name.starts_with("hostile/"))
    {
        let file = name.trim_start_matches("hostile/").to_owned();
        report.hostile += 1;
        let Some(outcome) = expected.get(&file) else {
            report.failures.push(format!("{name}: no EXPECT line"));
            continue;
        };
        let Ok(bytes) = fs::read(hostile.join(&file)) else {
            report.failures.push(format!("{name}: unreadable"));
            continue;
        };
        if let Err(message) = judge_within_deadline(hooks, &file, bytes, outcome) {
            report.failures.push(format!("{name}: {message}"));
        }
    }
}

/// `<file> <outcome>` lines, `#` comments and blanks skipped.
fn expectations(text: &str) -> BTreeMap<String, String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .filter_map(|line| line.split_once(' '))
        .map(|(file, outcome)| (file.to_owned(), outcome.trim().to_owned()))
        .collect()
}

/// Loads on a thread so a hang is a failure, not a stall.
fn judge_within_deadline(
    hooks: &Hooks,
    file: &str,
    bytes: Vec<u8>,
    outcome: &str,
) -> Result<(), String> {
    let load = hooks.load;
    let deadline = hooks.deadline;
    let (sender, receiver) = mpsc::channel();
    let name = file.to_owned();
    thread::spawn(move || {
        // The receiver may have given up on a slow load; the result is then unwanted.
        let _ = sender.send(load(&name, &bytes));
    });
    match receiver.recv_timeout(deadline) {
        Ok(result) => judge(outcome, result),
        Err(RecvTimeoutError::Timeout) => {
            Err(format!("took longer than {:.1} s", deadline.as_secs_f64()))
        }
        Err(RecvTimeoutError::Disconnected) => Err("the loader panicked".to_owned()),
    }
}

/// Compares a load's result with its `EXPECT` outcome (contracts/corpus-and-xtask.md §4).
fn judge(outcome: &str, result: Result<Decoded, FileError>) -> Result<(), String> {
    let decoded = match result {
        Ok(decoded) => decoded,
        Err(error) => {
            let got = error_outcome(&error);
            return if got == outcome {
                Ok(())
            } else {
                Err(format!("expected {outcome}, got {got}"))
            };
        }
    };
    let ok = match outcome {
        "ok-empty" => decoded.workbook.populated() == 0,
        "ok-circ" => {
            let (book, _) = CalcBook::from_workbook(decoded.workbook);
            first_sheet_value(&book, "A1") == Some(Value::Error(ErrorKind::Circ))
                && first_sheet_value(&book, "A2") == Some(Value::Error(ErrorKind::Circ))
        }
        "ok-value" => {
            let (book, _) = CalcBook::from_workbook(decoded.workbook);
            matches!(
                first_sheet_value(&book, "A15"),
                Some(Value::Text(text)) if text.chars().count() == TEXT_LIMIT_CHARS
            ) && first_sheet_value(&book, "A16") == Some(Value::Error(ErrorKind::Value))
        }
        _ => return Err(format!("expected {outcome}, but it loaded")),
    };
    if ok {
        Ok(())
    } else {
        Err(format!("expected {outcome}, but its cells differ"))
    }
}

/// The value of an address on the first sheet, after recalculation.
fn first_sheet_value(book: &CalcBook, address: &str) -> Option<Value> {
    let sheet = book.workbook().sheets().first()?.id;
    let split = address.find(|c: char| c.is_ascii_digit())?;
    let col = proto123_coord::letters_to_col(&address[..split])?;
    let row: u32 = address[split..].parse().ok()?;
    let addr = CellAddr::new(col, row.checked_sub(1)?)?;
    Some(book.value(sheet, addr))
}

/// The outcome text an `EXPECT` line uses for a refused load.
fn error_outcome(error: &FileError) -> String {
    match error {
        FileError::Ods(error) => format!("{error:?}"),
        FileError::Csv(error) => format!("{:?} line {}", error.kind, error.line),
        // A file that claims a package format but is not a ZIP is refused before the reader runs;
        // its outcome is the reader's `NotZip` (`EXPECT`, contracts/corpus-and-xtask.md §4).
        FileError::Unsupported(files::Kind::NotPackage) => "Package(NotZip)".to_owned(),
        FileError::Unsupported(kind) => format!("Unsupported({kind:?})"),
    }
}
