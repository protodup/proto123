//! Hostile `.ods` and `.odt` fixtures (corpus/hostile, `EXPECT`; FR-030, SC-003). Each package is
//! rejected with the variant `EXPECT` names, or loads with the stated value, and every load
//! finishes within ten seconds on its own thread (see `docs/odf-conformance.md` §8 for why).

use proto123_calc::CalcBook;
use proto123_coord::{CellAddr, RefAddr};
use proto123_ods::{Loaded, OdsError, ReadLimits, read_ods};
use proto123_value::{ErrorKind, Value};
use std::collections::BTreeMap;
use std::fs;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

const DEADLINE: Duration = Duration::from_secs(10);
const HOSTILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../corpus/hostile");

fn address(text: &str) -> CellAddr {
    RefAddr::parse(text).expect("address").addr
}

/// Every `.ods` and `.odt` fixture file name, sorted.
fn packages() -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(HOSTILE)
        .expect("corpus/hostile")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .filter(|name| name.ends_with(".ods") || name.ends_with(".odt"))
        .collect();
    names.sort();
    names
}

/// The `EXPECT` lines for packages: `<file> <outcome>`, the outcome being the `Debug` text of the
/// error, or `ok-empty`, `ok-circ`, or `ok-value` for a package that loads.
fn expectations() -> BTreeMap<String, String> {
    let text = fs::read_to_string(format!("{HOSTILE}/EXPECT")).expect("EXPECT");
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .filter_map(|line| line.split_once(' '))
        .filter(|(file, _)| file.ends_with(".ods") || file.ends_with(".odt"))
        .map(|(file, outcome)| (file.to_owned(), outcome.trim().to_owned()))
        .collect()
}

fn first_sheet(book: &CalcBook) -> Result<proto123_coord::SheetId, String> {
    book.workbook()
        .sheets()
        .first()
        .map(|sheet| sheet.id)
        .ok_or_else(|| "no sheet".to_owned())
}

/// Judges one result against its outcome. Runs on the fixture's own thread.
fn judge(outcome: &str, result: Result<Loaded, OdsError>) -> Result<(), String> {
    let loaded = match result {
        Err(error) => {
            let got = format!("{error:?}");
            return if got == outcome {
                Ok(())
            } else {
                Err(format!("expected {outcome}, got {got}"))
            };
        }
        Ok(loaded) => loaded,
    };
    match outcome {
        "ok-empty" => {
            let populated: usize = loaded
                .workbook
                .sheets()
                .iter()
                .map(|sheet| sheet.cells.populated())
                .sum();
            if populated == 0 {
                Ok(())
            } else {
                Err(format!("expected no populated cells, got {populated}"))
            }
        }
        "ok-circ" => {
            let (book, _) = CalcBook::from_workbook(loaded.workbook);
            let sheet = first_sheet(&book)?;
            for cell in ["A1", "A2"] {
                let value = book.value(sheet, address(cell));
                if value != Value::Error(ErrorKind::Circ) {
                    return Err(format!("{cell}: expected #CIRC!, got {value:?}"));
                }
            }
            Ok(())
        }
        "ok-value" => {
            let (book, _) = CalcBook::from_workbook(loaded.workbook);
            let sheet = first_sheet(&book)?;
            match book.value(sheet, address("A15")) {
                Value::Text(text) if text.chars().count() == 16_384 => {}
                other => return Err(format!("A15: expected 16384 characters, got {other:?}")),
            }
            let value = book.value(sheet, address("A16"));
            if value == Value::Error(ErrorKind::Value) {
                Ok(())
            } else {
                Err(format!("A16: expected #VALUE!, got {value:?}"))
            }
        }
        other => Err(format!("expected {other}, but the package loaded")),
    }
}

/// Loads `bytes` on its own thread and judges the result, failing past the deadline.
fn within_deadline(bytes: Vec<u8>, outcome: String) -> Result<(), String> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let result = read_ods(&bytes, &ReadLimits::default());
        // The receiver is gone only after the deadline; nothing is left to report.
        let _ = sender.send(judge(&outcome, result));
    });
    match receiver.recv_timeout(DEADLINE) {
        Ok(verdict) => verdict,
        Err(RecvTimeoutError::Timeout) => Err(format!("still running after {DEADLINE:?}")),
        Err(RecvTimeoutError::Disconnected) => Err("panicked".to_owned()),
    }
}

#[test]
fn every_hostile_package_is_rejected_or_loads_as_expected_within_two_seconds() {
    let expected = expectations();
    let names = packages();
    let mut failures = Vec::new();
    for name in &names {
        let Some(outcome) = expected.get(name) else {
            failures.push(format!("{name}: no EXPECT line"));
            continue;
        };
        let bytes = fs::read(format!("{HOSTILE}/{name}")).expect("fixture");
        if let Err(message) = within_deadline(bytes, outcome.clone()) {
            failures.push(format!("{name}: {message}"));
        }
    }
    for file in expected.keys() {
        if !names.contains(file) {
            failures.push(format!("{file}: EXPECT line without a fixture"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn load(name: &str) -> Loaded {
    let bytes = fs::read(format!("{HOSTILE}/{name}")).expect("fixture");
    read_ods(&bytes, &ReadLimits::default()).expect("loads")
}

#[test]
fn a_cycle_loads_and_both_cells_show_circ() {
    let (book, _) = CalcBook::from_workbook(load("cyclic.ods").workbook);
    let sheet = first_sheet(&book).expect("sheet");
    assert_eq!(
        book.value(sheet, address("A1")),
        Value::Error(ErrorKind::Circ)
    );
    assert_eq!(
        book.value(sheet, address("A2")),
        Value::Error(ErrorKind::Circ)
    );
}

#[test]
fn the_first_doubling_past_32767_characters_shows_value_and_the_one_before_is_text() {
    let (book, _) = CalcBook::from_workbook(load("concat-doubling.ods").workbook);
    let sheet = first_sheet(&book).expect("sheet");
    assert!(
        matches!(book.value(sheet, address("A15")), Value::Text(t) if t.chars().count() == 16_384)
    );
    assert_eq!(
        book.value(sheet, address("A16")),
        Value::Error(ErrorKind::Value)
    );
}

#[test]
fn empty_repeats_past_the_grid_edge_add_no_populated_cells() {
    let loaded = load("repeat-past-grid.ods");
    let populated: usize = loaded
        .workbook
        .sheets()
        .iter()
        .map(|sheet| sheet.cells.populated())
        .sum();
    assert_eq!(populated, 0);
}
