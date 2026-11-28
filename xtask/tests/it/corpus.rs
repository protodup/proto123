//! `cargo xtask corpus`: sources build deterministically, `--check` names each stale fixture, and
//! a missing corpus or an unbuildable source fails with its exit code (contracts/corpus-and-xtask.md §2).

use proto123_testkit::zipbuild;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;
use xtask::corpus::{build_all, run, stale};

/// A repository layout under the test target dir with `corpus/src/hostile/<name>` sources.
fn repo(name: &str, sources: &[(&str, &str)]) -> PathBuf {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("corpus-xtask")
        .join(name);
    let _ = fs::remove_dir_all(&root);
    for (fixture, build_txt) in sources {
        let dir = root.join("corpus/src/hostile").join(fixture);
        fs::create_dir_all(&dir).expect("create source");
        fs::write(dir.join("gen.txt"), build_txt).expect("write gen.txt");
    }
    root
}

#[test]
fn each_source_directory_builds_one_fixture_named_by_the_directory() {
    let root = repo("names", &[("a.ods", "cells 3\n")]);
    let built = build_all(&root.join("corpus")).expect("builds");
    assert_eq!(built.len(), 1);
    assert_eq!(built[0].relative, "hostile/a.ods");
    let direct = zipbuild::build(&root.join("corpus/src/hostile/a.ods")).expect("builds");
    assert_eq!(built[0].bytes, direct);
}

#[test]
fn rebuilding_is_byte_identical_and_check_passes_afterwards() {
    let root = repo(
        "idempotent",
        &[("a.ods", "cells 3\n"), ("b.ods", "sheets 2\n")],
    );
    let corpus = root.join("corpus");
    let built = build_all(&corpus).expect("builds");
    assert_eq!(stale(&corpus, &built).len(), 2, "nothing committed yet");
    assert_eq!(run(&root, false), ExitCode::SUCCESS);
    let rebuilt = build_all(&corpus).expect("builds again");
    assert_eq!(built, rebuilt);
    assert!(stale(&corpus, &rebuilt).is_empty());
    assert_eq!(run(&root, true), ExitCode::SUCCESS);
}

#[test]
fn check_names_the_fixture_whose_committed_bytes_differ() {
    let root = repo("stale", &[("a.ods", "cells 3\n"), ("b.ods", "sheets 2\n")]);
    let corpus = root.join("corpus");
    assert_eq!(run(&root, false), ExitCode::SUCCESS);
    fs::write(corpus.join("hostile/b.ods"), b"edited by hand").expect("edit fixture");
    let built = build_all(&corpus).expect("builds");
    assert_eq!(stale(&corpus, &built), vec!["hostile/b.ods".to_owned()]);
    assert_eq!(run(&root, true), ExitCode::from(1));
}

#[test]
fn a_missing_committed_fixture_counts_as_stale() {
    let root = repo("missing", &[("a.ods", "cells 3\n")]);
    assert_eq!(run(&root, true), ExitCode::from(1));
}

#[test]
fn a_repository_without_corpus_exits_2() {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("corpus-xtask")
        .join("no-corpus");
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("create root");
    assert_eq!(run(&root, true), ExitCode::from(2));
}

#[test]
fn a_source_that_cannot_build_fails_naming_its_fixture() {
    let root = repo("broken", &[("bad.ods", "bogus 1\n")]);
    let error = build_all(&root.join("corpus")).expect_err("unknown generator");
    assert!(error.starts_with("hostile/bad.ods:"), "{error}");
    assert_eq!(run(&root, false), ExitCode::from(2));
}
