//! Native file adapter (T060; contracts/native-cli.md "File system rules", FR-021). Runs in a
//! fresh temporary directory per test and removes it afterwards.

use proto123_engine::IoError;
use proto123_term::fs as term_fs;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("proto123-fs-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).expect("create scratch directory");
        Self(dir)
    }

    fn path(&self, name: &str) -> String {
        self.0.join(name).to_string_lossy().into_owned()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The entries left in `dir`, sorted.
fn entries(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .expect("list scratch directory")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn a_written_file_reads_back_with_its_absolute_path_and_no_temporary_file() {
    let dir = Scratch::new();
    let target = dir.path("book.ods");

    let resolved = term_fs::write_file(&target, b"package", false, None).expect("write");
    assert_eq!(resolved, target);

    let loaded = term_fs::read_file(&target, 1024).expect("read back");
    assert_eq!(loaded.bytes, b"package");
    assert_eq!(loaded.name, "book.ods");
    assert_eq!(loaded.resolved, target);
    assert_eq!(entries(&dir.0), vec!["book.ods".to_owned()]);
}

#[test]
fn a_failed_save_leaves_the_existing_file_intact() {
    let dir = Scratch::new();
    let target = dir.path("book.ods");
    term_fs::write_file(&target, b"original", false, None).expect("first write");

    // The temporary name is taken by a directory, so creating it fails; the target must survive.
    let temp = dir
        .0
        .join(format!("book.ods.proto123-tmp-{}", std::process::id()));
    fs::create_dir(&temp).expect("block the temporary name");

    let error = term_fs::write_file(&target, b"replacement", true, None).expect_err("blocked");
    assert_eq!(error, IoError::Exists);
    assert_eq!(fs::read(&target).expect("target"), b"original");
}

#[test]
fn a_directory_as_the_target_is_an_invalid_path() {
    let dir = Scratch::new();
    let sub = dir.path("folder");
    fs::create_dir(&sub).expect("make directory");

    assert_eq!(
        term_fs::write_file(&sub, b"x", true, None),
        Err(IoError::InvalidPath)
    );
    assert_eq!(
        term_fs::read_file(&sub, 1024).err(),
        Some(IoError::InvalidPath)
    );
}

#[test]
fn an_existing_other_file_is_refused_unless_overwrite_or_the_source() {
    let dir = Scratch::new();
    let target = dir.path("book.ods");
    term_fs::write_file(&target, b"first", false, None).expect("first write");

    assert_eq!(
        term_fs::write_file(&target, b"second", false, None),
        Err(IoError::Exists)
    );
    assert_eq!(fs::read(&target).expect("target"), b"first");

    // The document's own file may be written without asking (host-io §2).
    term_fs::write_file(&target, b"own", false, Some(&target)).expect("own file");
    assert_eq!(fs::read(&target).expect("target"), b"own");

    term_fs::write_file(&target, b"third", true, None).expect("overwrite");
    assert_eq!(fs::read(&target).expect("target"), b"third");
}

#[test]
fn a_missing_file_is_not_found_and_an_oversized_one_is_too_large() {
    let dir = Scratch::new();
    assert_eq!(
        term_fs::read_file(&dir.path("missing.ods"), 1024).err(),
        Some(IoError::NotFound)
    );

    let target = dir.path("big.ods");
    fs::write(&target, vec![0u8; 100]).expect("write big");
    assert_eq!(
        term_fs::read_file(&target, 99).err(),
        Some(IoError::TooLarge)
    );
    assert!(term_fs::read_file(&target, 100).is_ok());
}
