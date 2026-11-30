//! `cargo xtask ods-conformance` catches each seeded defect and names the fixture or rule it
//! breaks (T127; contracts/corpus-and-xtask.md §3, spec US7).

use proto123_engine::files::{self, Decoded, FileError};
use proto123_model::Workbook;
use proto123_package::{Budget, Package, PackageWriter, ReadLimits};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;
use xtask::conformance::{Hooks, command, run};

const SAVE_TIME: u64 = 1_700_000_000_000;

/// Every test that runs the whole check takes this lock. Each run starts its hostile loads on
/// threads with a two-second deadline, so runs in parallel slow each other past that deadline on a
/// loaded machine and fail for no fault in the fixtures.
static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// A copy of the real corpus and attribution table, which a test may then break.
fn sandbox(name: &str) -> PathBuf {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("conformance")
        .join(name);
    let _ = fs::remove_dir_all(&root);
    copy_dir(&repo().join("corpus"), &root.join("corpus"));
    fs::copy(repo().join("ATTRIBUTION.md"), root.join("ATTRIBUTION.md")).expect("attribution");
    root
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("create");
    for entry in fs::read_dir(from).expect("read") {
        let entry = entry.expect("entry");
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).expect("copy");
        }
    }
}

/// Rebuilds the package with every entry DEFLATEd, which breaks the STORED `mimetype` rule.
fn deflated_mimetype(workbook: &Workbook) -> Vec<u8> {
    let bytes = files::encode(workbook, proto123_engine::UtcMillis(SAVE_TIME));
    let package = Package::open(&bytes, &ReadLimits::default()).expect("own package opens");
    let names: Vec<String> = package.names().map(str::to_owned).collect();
    let mut writer = PackageWriter::new();
    for name in names {
        let mut budget = Budget::new(ReadLimits::default().decompressed_bytes);
        let data = package.read(&name, &mut budget).expect("entry reads");
        writer.add_deflated(&name, &data);
    }
    writer.finish(0x0021_0000)
}

/// The deadline the timeout test runs under: short, so the test stays quick.
const SHORT_DEADLINE: Duration = Duration::from_millis(300);

/// A loader that takes longer than `SHORT_DEADLINE` on the bomb fixture.
fn slow_on_bomb(name: &str, bytes: &[u8]) -> Result<Decoded, FileError> {
    if name == "bomb.ods" {
        std::thread::sleep(Duration::from_secs(1));
    }
    files::decode(name, bytes)
}

#[test]
fn the_real_corpus_passes_every_step() {
    let _serial = serial();
    let report = run(&repo(), &Hooks::standard());
    assert!(!report.missing_corpus);
    assert!(report.failures.is_empty(), "{:#?}", report.failures);
    assert_eq!(report.valid, 9);
    assert_eq!(report.hostile, 23);
    assert_eq!(report.writer_checks, 24);
}

#[test]
fn a_deflated_mimetype_fails_the_writer_rule_by_name() {
    let _serial = serial();
    let hooks = Hooks {
        write: deflated_mimetype,
        ..Hooks::standard()
    };
    let report = run(&repo(), &hooks);
    assert!(
        report
            .failures
            .iter()
            .any(|f| f.ends_with("writer: mimetype must be STORED")),
        "{:#?}",
        report.failures
    );
}

#[test]
fn a_fixture_without_an_attribution_row_is_named() {
    let _serial = serial();
    let root = sandbox("no-row");
    fs::copy(
        root.join("corpus/valid/empty.ods"),
        root.join("corpus/valid/extra.ods"),
    )
    .expect("copy");
    let report = run(&root, &Hooks::standard());
    assert!(
        report
            .failures
            .contains(&"valid/extra.ods: provenance: no ATTRIBUTION.md row".to_owned()),
        "{:#?}",
        report.failures
    );
}

#[test]
fn an_attribution_row_naming_a_missing_file_is_named() {
    let _serial = serial();
    let root = sandbox("ghost-row");
    let mut text = fs::read_to_string(root.join("ATTRIBUTION.md")).expect("read");
    text.push_str("\n| `corpus/valid/ghost.ods` | Missing | Nobody | MIT OR Apache-2.0 |\n");
    fs::write(root.join("ATTRIBUTION.md"), text).expect("write");
    let report = run(&root, &Hooks::standard());
    assert!(
        report.failures.contains(
            &"valid/ghost.ods: provenance: ATTRIBUTION.md names a missing file".to_owned()
        ),
        "{:#?}",
        report.failures
    );
}

#[test]
fn an_unlisted_populated_cell_fails_the_fixture() {
    let _serial = serial();
    let root = sandbox("unlisted");
    let path = root.join("corpus/valid/references.ods.expect");
    let text = fs::read_to_string(&path).expect("read");
    let without: String = text
        .lines()
        .filter(|line| *line != "cell Income!A3 number 3")
        .map(|line| format!("{line}\n"))
        .collect();
    assert_ne!(text, without, "the line was removed");
    fs::write(&path, without).expect("write");
    let report = run(&root, &Hooks::standard());
    assert!(
        report
            .failures
            .contains(&"valid/references.ods: Income!A3: populated but not listed".to_owned()),
        "{:#?}",
        report.failures
    );
}

#[test]
fn a_hostile_fixture_with_the_wrong_variant_fails_naming_both() {
    let _serial = serial();
    let root = sandbox("wrong-variant");
    let path = root.join("corpus/hostile/EXPECT");
    let text = fs::read_to_string(&path).expect("read");
    let edited = text.replace(
        "truncated.ods Package(Truncated)",
        "truncated.ods Package(NotZip)",
    );
    assert_ne!(text, edited, "the line was changed");
    fs::write(&path, edited).expect("write");
    let report = run(&root, &Hooks::standard());
    assert!(
        report.failures.contains(
            &"hostile/truncated.ods: expected Package(NotZip), got Package(Truncated)".to_owned()
        ),
        "{:#?}",
        report.failures
    );
}

#[test]
fn a_loader_that_outlasts_the_deadline_fails_as_a_timeout() {
    let _serial = serial();
    let hooks = Hooks {
        load: slow_on_bomb,
        deadline: SHORT_DEADLINE,
        ..Hooks::standard()
    };
    let report = run(&repo(), &hooks);
    assert!(
        report
            .failures
            .contains(&"hostile/bomb.ods: took longer than 0.3 s".to_owned()),
        "{:#?}",
        report.failures
    );
}

#[test]
fn a_missing_corpus_exits_two() {
    let _serial = serial();
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("conformance")
        .join("no-corpus");
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("create");
    assert_eq!(command(&root, &Hooks::standard()), ExitCode::from(2));
}
