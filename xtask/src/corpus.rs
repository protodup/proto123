//! `cargo xtask corpus` and `cargo xtask corpus --check` (contracts/corpus-and-xtask.md §2).
//! Rebuilds every binary fixture from `corpus/src/<kind>/<fixture>/` with the test-only builder
//! `proto123_testkit::zipbuild`, named by its directory: `corpus/<kind>/<fixture>`.
//! Deterministic, so `--check` compares bytes and names each fixture that differs.

use proto123_testkit::zipbuild;
use std::fs;
use std::path::Path;
use std::process::ExitCode;

/// Fixture kinds under `corpus/src/`, in the order they are built.
const KINDS: [&str; 2] = ["valid", "hostile"];

/// One fixture: its path under `corpus/` and the bytes its source builds.
#[derive(Debug, PartialEq, Eq)]
pub struct Built {
    pub relative: String,
    pub bytes: Vec<u8>,
}

/// Builds every fixture source under `corpus/src/`. A missing `src/` or kind builds nothing.
pub fn build_all(corpus: &Path) -> Result<Vec<Built>, String> {
    let mut out = Vec::new();
    for kind in KINDS {
        let source = corpus.join("src").join(kind);
        if !source.is_dir() {
            continue;
        }
        let mut names = Vec::new();
        for item in fs::read_dir(&source).map_err(|e| format!("{}: {e}", source.display()))? {
            let item = item.map_err(|e| format!("{}: {e}", source.display()))?;
            if item.path().is_dir() {
                names.push(item.file_name().to_string_lossy().into_owned());
            }
        }
        names.sort();
        for name in names {
            let bytes =
                zipbuild::build(&source.join(&name)).map_err(|e| format!("{kind}/{name}: {e}"))?;
            out.push(Built {
                relative: format!("{kind}/{name}"),
                bytes,
            });
        }
    }
    Ok(out)
}

/// The fixtures whose committed bytes are missing or differ from what their source builds.
pub fn stale(corpus: &Path, built: &[Built]) -> Vec<String> {
    built
        .iter()
        .filter(|fixture| {
            fs::read(corpus.join(&fixture.relative)).ok().as_deref()
                != Some(fixture.bytes.as_slice())
        })
        .map(|fixture| fixture.relative.clone())
        .collect()
}

/// Runs the command for the repository at `root`. Exit 2 when `corpus/` is missing or a source
/// cannot be built, 1 when `check` finds stale fixtures, 0 otherwise.
pub fn run(root: &Path, check: bool) -> ExitCode {
    let corpus = root.join("corpus");
    if !corpus.is_dir() {
        eprintln!("corpus: {} is missing", corpus.display());
        return ExitCode::from(2);
    }
    let built = match build_all(&corpus) {
        Ok(built) => built,
        Err(error) => {
            eprintln!("corpus: {error}");
            return ExitCode::from(2);
        }
    };
    if check {
        let stale = stale(&corpus, &built);
        if stale.is_empty() {
            println!("corpus: ok ({} fixtures)", built.len());
            return ExitCode::SUCCESS;
        }
        for name in &stale {
            eprintln!("corpus: {name} differs from its source (run `cargo xtask corpus`)");
        }
        return ExitCode::from(1);
    }
    for fixture in &built {
        let target = corpus.join(&fixture.relative);
        let written = target
            .parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| fs::write(&target, &fixture.bytes));
        if let Err(error) = written {
            eprintln!("corpus: cannot write {}: {error}", target.display());
            return ExitCode::from(2);
        }
    }
    println!("corpus: wrote {} fixtures", built.len());
    ExitCode::SUCCESS
}
