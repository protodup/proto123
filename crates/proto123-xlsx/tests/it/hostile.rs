//! Hostile `.xlsx` inputs (contracts/corpus-and-xtask.md §3 step 6; FR-030, SC-003). Each
//! fixture in `corpus/hostile/` must produce the outcome its `EXPECT` line names, within the
//! two-second deadline.

use proto123_package::ReadLimits;
use proto123_xlsx::read_xlsx;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const DEADLINE: Duration = Duration::from_secs(2);

fn corpus() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../corpus")
}

/// The `EXPECT` lines for the `.xlsx`, `.xlsm`, and `.xls` fixtures, as `(file, outcome)`.
fn expectations() -> Vec<(String, String)> {
    let text =
        std::fs::read_to_string(corpus().join("hostile/EXPECT")).expect("EXPECT is readable");
    text.lines()
        .map(|line| line.split('#').next().unwrap_or_default().trim())
        .filter_map(|line| line.split_once(' '))
        .filter(|(file, _)| {
            file.ends_with(".xlsx") || file.ends_with(".xlsm") || file.ends_with(".xls")
        })
        .map(|(file, outcome)| (file.to_owned(), outcome.trim().to_owned()))
        .collect()
}

#[test]
fn every_xlsx_hostile_fixture_yields_its_expected_outcome_within_the_deadline() {
    let expected = expectations();
    assert!(!expected.is_empty(), "EXPECT names xlsx fixtures");
    for (file, outcome) in expected {
        let bytes = std::fs::read(corpus().join("hostile").join(&file)).expect("fixture exists");
        let started = Instant::now();
        let result = read_xlsx(&bytes, &ReadLimits::default());
        let elapsed = started.elapsed();
        assert!(elapsed < DEADLINE, "{file} took {elapsed:?}");
        let got = match result {
            Ok(_) => "ok".to_owned(),
            Err(error) => format!("{error:?}"),
        };
        assert_eq!(got, outcome, "{file}");
    }
}
