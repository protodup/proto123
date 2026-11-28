//! Open and save timings for a large workbook (T139; SC-004, quickstart §7). Ignored by default:
//! run in release mode with `cargo test -p proto123-engine --release --test it io_perf -- --ignored --nocapture`.

use proto123_calc::CalcBook;
use proto123_coord::CellAddr;
use proto123_engine::{UtcMillis, files};
use proto123_formula::{Flavour, Formula};
use proto123_model::{CellContent, Workbook, Worksheet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

const NOW: UtcMillis = UtcMillis(1_700_000_000_000);
const LIMIT: Duration = Duration::from_secs(2);

/// Three sheets with 100,000 populated cells in all: 75,000 numbers in column A and 25,000
/// formulas in column B, each formula doubling the number above it in its own sheet.
fn large_workbook() -> Workbook {
    let mut book = Workbook::new();
    let first = book.sheets()[0].id;
    book.set_name(first, "Sheet1").expect("name");
    for name in ["Sheet2", "Sheet3"] {
        let id = book.alloc_id();
        let index = book.sheets().len();
        book.insert_sheet(index, Worksheet::new(id, name))
            .expect("sheet");
    }
    let ids: Vec<_> = book.sheets().iter().map(|s| s.id).collect();
    // 25,000 numbers and 8,334 / 8,333 / 8,333 formulas per sheet: 100,000 cells in all.
    let formulas = [8_334_u32, 8_333, 8_333];
    for (sheet_index, id) in ids.into_iter().enumerate() {
        let ws = book.sheet_mut(id).expect("sheet");
        for row in 0..25_000_u32 {
            let addr = CellAddr::new(0, row).expect("addr");
            ws.cells
                .set_content(addr, Some(CellContent::Number(f64::from(row) + 0.5)));
        }
        for row in 0..formulas[sheet_index] {
            let addr = CellAddr::new(1, row).expect("addr");
            let source = format!("=A{}*2", row + 1);
            let formula = Formula::parse(&source[1..], Flavour::Canonical).expect("formula");
            ws.cells
                .set_content(addr, Some(CellContent::Formula(formula)));
        }
    }
    book
}

#[test]
#[ignore = "timing check; run in release mode with --ignored"]
fn a_100k_cell_workbook_opens_and_saves_within_two_seconds() {
    let book = large_workbook();
    assert_eq!(book.populated(), 100_000);

    let started = Instant::now();
    let bytes = files::encode(&book, NOW);
    let save = started.elapsed();

    let started = Instant::now();
    let decoded = files::decode("large.ods", &bytes).expect("opens");
    let (_calc, _report) = CalcBook::from_workbook(decoded.workbook);
    let open = started.elapsed();

    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let big = dir.join("io-perf-100k.ods");
    std::fs::write(&big, &bytes).expect("write");
    eprintln!(
        "io_perf: 100k cells: open {open:?}, save {save:?}, wrote {}",
        big.display()
    );
    assert!(open < LIMIT, "open with recalculation took {open:?}");
    assert!(save < LIMIT, "save took {save:?}");
}

#[test]
#[ignore = "writes the 3 x 10,000-cell browser timing file; run with --ignored"]
fn a_3_by_10k_workbook_is_written_for_the_browser_timings() {
    let mut book = Workbook::new();
    let first = book.sheets()[0].id;
    book.set_name(first, "Sheet1").expect("name");
    for name in ["Sheet2", "Sheet3"] {
        let id = book.alloc_id();
        let index = book.sheets().len();
        book.insert_sheet(index, Worksheet::new(id, name))
            .expect("sheet");
    }
    let ids: Vec<_> = book.sheets().iter().map(|s| s.id).collect();
    for id in ids {
        let ws = book.sheet_mut(id).expect("sheet");
        for row in 0..10_000_u32 {
            let addr = CellAddr::new(0, row).expect("addr");
            ws.cells
                .set_content(addr, Some(CellContent::Number(f64::from(row))));
        }
    }
    let bytes = files::encode(&book, NOW);
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("io-perf-3x10k.ods");
    std::fs::write(&path, &bytes).expect("write");
    eprintln!("io_perf: 3 x 10k cells wrote {}", path.display());
}
