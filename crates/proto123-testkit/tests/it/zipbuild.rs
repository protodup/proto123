//! The fixture builder: each `build.txt` key and `gen.txt` generator produces the damage it names,
//! and the same directory always builds the same bytes (contracts/corpus-and-xtask.md §1).

use proto123_coord::CellAddr;
use proto123_ods::{OdsError, read_ods};
use proto123_package::{Budget, Package, PackageError, ReadLimits};
use proto123_testkit::zipbuild::{BuildError, build};
use std::fs;
use std::path::PathBuf;

/// A fresh fixture directory under the test target dir, holding `files`.
fn fixture(name: &str, files: &[(&str, &[u8])]) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("zipbuild")
        .join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create fixture dir");
    for (path, bytes) in files {
        let target = dir.join(path);
        fs::create_dir_all(target.parent().unwrap_or(&dir)).expect("create fixture dir");
        fs::write(&target, bytes).expect("write fixture file");
    }
    dir
}

fn text(s: &str) -> &[u8] {
    s.as_bytes()
}

fn sheet_addr(text: &str) -> CellAddr {
    proto123_coord::RefAddr::parse(text).expect("address").addr
}

/// The `Cells`-style count of populated cells across every sheet of an `.ods` package.
fn populated(bytes: &[u8]) -> usize {
    let loaded = read_ods(bytes, &ReadLimits::default()).expect("loads");
    loaded
        .workbook
        .sheets()
        .iter()
        .map(|sheet| sheet.cells.populated())
        .sum()
}

#[test]
fn a_default_package_is_a_readable_spreadsheet_with_mimetype_first_and_stored() {
    let dir = fixture("default", &[]);
    let bytes = build(&dir).expect("builds");
    let package = Package::open(&bytes, &ReadLimits::default()).expect("opens");
    let first = package.first_local().expect("first entry");
    assert_eq!(first.name, "mimetype");
    assert_eq!(first.method, 0, "mimetype is stored");
    let loaded = read_ods(&bytes, &ReadLimits::default()).expect("reads as ODS");
    assert_eq!(loaded.workbook.sheets().len(), 1);
}

#[test]
fn an_ooxml_source_gets_no_opendocument_parts() {
    let dir = fixture(
        "ooxml-only",
        &[(
            "[Content_Types].xml",
            b"<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"/>",
        )],
    );
    let bytes = build(&dir).expect("builds");
    let package = Package::open(&bytes, &ReadLimits::default()).expect("opens");
    let names: Vec<&str> = package.names().collect();
    assert_eq!(
        names,
        ["[Content_Types].xml"],
        "no mimetype, content.xml, or manifest"
    );
}

#[test]
fn the_same_directory_builds_the_same_bytes_every_time() {
    let dir = fixture(
        "determinism",
        &[
            ("content.xml", text("<x/>")),
            ("build.txt", text("method.content.xml = stored")),
        ],
    );
    let first = build(&dir).expect("builds");
    let second = build(&dir).expect("builds again");
    assert_eq!(first, second);
}

#[test]
fn method_and_order_keys_change_the_first_entry_and_its_compression() {
    let dir = fixture(
        "method-order",
        &[(
            "build.txt",
            text("method.mimetype = deflate\norder = content.xml,mimetype\n"),
        )],
    );
    let bytes = build(&dir).expect("builds");
    let package = Package::open(&bytes, &ReadLimits::default()).expect("opens");
    let first = package.first_local().expect("first entry");
    assert_eq!(first.name, "content.xml");
    let names: Vec<&str> = package.names().collect();
    assert_eq!(names[0], "content.xml");
    assert_eq!(names[1], "mimetype");
    let mut budget = Budget::new(u64::MAX);
    assert!(package.read("mimetype", &mut budget).is_ok());
}

#[test]
fn an_extra_field_is_written_into_the_local_header_only() {
    let dir = fixture(
        "extra",
        &[("build.txt", text("extra.mimetype = cafe0000\n"))],
    );
    let bytes = build(&dir).expect("builds");
    let first = Package::open(&bytes, &ReadLimits::default())
        .expect("opens")
        .first_local()
        .expect("first entry");
    assert_eq!(first.extra_len, 4);
}

#[test]
fn encrypt_flag_makes_the_package_refused_as_encrypted() {
    let dir = fixture(
        "encrypt",
        &[("build.txt", text("encrypt-flag.content.xml = true\n"))],
    );
    let bytes = build(&dir).expect("builds");
    assert_eq!(
        Package::open(&bytes, &ReadLimits::default()).map(|_| ()),
        Err(PackageError::Encrypted)
    );
}

#[test]
fn truncate_cuts_the_archive_and_the_reader_refuses_it() {
    let dir = fixture("truncate", &[("build.txt", text("truncate = 200\n"))]);
    let bytes = build(&dir).expect("builds");
    assert_eq!(bytes.len(), 200);
    assert!(read_ods(&bytes, &ReadLimits::default()).is_err());
}

#[test]
fn raw_override_stores_other_bytes_under_the_original_crc() {
    let dir = fixture(
        "bad-crc",
        &[
            ("content.xml", text("<a/>")),
            ("tampered.xml", text("<b/>")),
            (
                "build.txt",
                text("raw-override.content.xml = tampered.xml\n"),
            ),
        ],
    );
    let bytes = build(&dir).expect("builds");
    let package = Package::open(&bytes, &ReadLimits::default()).expect("opens");
    assert!(
        !package.names().any(|name| name == "tampered.xml"),
        "override sources are not entries"
    );
    let error = package
        .read("content.xml", &mut Budget::new(u64::MAX))
        .expect_err("CRC does not match");
    assert_eq!(error, PackageError::Corrupt("CRC-32 mismatch"));
}

#[test]
fn raw_replaces_the_whole_output_with_the_file_bytes() {
    let dir = fixture(
        "raw",
        &[
            ("note.txt", text("not a package\n")),
            ("build.txt", text("raw = note.txt\n")),
        ],
    );
    assert_eq!(build(&dir).expect("builds"), b"not a package\n");
}

#[test]
fn a_bomb_payload_exceeds_the_decompression_budget() {
    let dir = fixture("bomb", &[("gen.txt", text("bomb content.xml 5000\n"))]);
    let bytes = build(&dir).expect("builds");
    let small = ReadLimits {
        decompressed_bytes: 1000,
        ..ReadLimits::default()
    };
    assert_eq!(
        read_ods(&bytes, &small).map(|_| ()),
        Err(OdsError::Package(PackageError::Limit(
            proto123_package::LimitKind::Decompressed
        )))
    );
}

#[test]
fn a_deep_payload_hits_the_xml_depth_limit_through_the_reader() {
    let dir = fixture("deep", &[("gen.txt", text("deep content.xml 200\n"))]);
    let bytes = build(&dir).expect("builds");
    assert_eq!(
        read_ods(&bytes, &ReadLimits::default()).map(|_| ()),
        Err(OdsError::Package(PackageError::Limit(
            proto123_package::LimitKind::XmlDepth
        )))
    );
}

#[test]
fn cells_generator_populates_exactly_that_many_cells() {
    let dir = fixture("cells", &[("gen.txt", text("cells 2500\n"))]);
    let bytes = build(&dir).expect("builds");
    assert_eq!(populated(&bytes), 2500);
}

#[test]
fn long_text_generator_exceeds_the_text_limit() {
    let dir = fixture("long-text", &[("gen.txt", text("long-text 40000\n"))]);
    let bytes = build(&dir).expect("builds");
    assert_eq!(
        read_ods(&bytes, &ReadLimits::default()).map(|_| ()),
        Err(OdsError::Package(PackageError::Limit(
            proto123_package::LimitKind::TextLength
        )))
    );
}

#[test]
fn concat_chain_writes_one_formula_per_row_after_the_seed() {
    let dir = fixture("chain", &[("gen.txt", text("concat-chain 16\n"))]);
    let bytes = build(&dir).expect("builds");
    assert_eq!(populated(&bytes), 16);
    let loaded = read_ods(&bytes, &ReadLimits::default()).expect("loads");
    let sheet = loaded.workbook.sheets().first().expect("sheet");
    assert!(sheet.cells.cell(sheet_addr("A1")).is_some());
    assert!(sheet.cells.cell(sheet_addr("A16")).is_some());
}

#[test]
fn repeat_past_grid_populates_no_cells() {
    let dir = fixture(
        "repeat",
        &[("gen.txt", text("repeat-past-grid Sheet1 16380 1000000\n"))],
    );
    let bytes = build(&dir).expect("builds");
    assert_eq!(populated(&bytes), 0);
}

#[test]
fn sheets_generator_makes_that_many_sheets() {
    let dir = fixture("sheets", &[("gen.txt", text("sheets 3\n"))]);
    let bytes = build(&dir).expect("builds");
    let loaded = read_ods(&bytes, &ReadLimits::default()).expect("loads");
    assert_eq!(loaded.workbook.sheets().len(), 3);
}

#[test]
fn cfb_generator_writes_the_compound_signature_and_its_stream_name() {
    let dir = fixture("cfb", &[("gen.txt", text("cfb encrypted-package\n"))]);
    let bytes = build(&dir).expect("builds");
    assert_eq!(
        &bytes[..8],
        &[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]
    );
    let stream: Vec<u8> = "EncryptedPackage"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    assert!(bytes.windows(stream.len()).any(|window| window == stream));
}

#[test]
fn an_unknown_key_names_its_file_and_line() {
    let dir = fixture("syntax", &[("build.txt", text("# comment\nbogus = 1\n"))]);
    assert_eq!(
        build(&dir),
        Err(BuildError::Syntax {
            file: "build.txt",
            line: 2,
            reason: "unknown key \"bogus\"".to_owned(),
        })
    );
}

#[test]
fn a_key_naming_a_missing_entry_is_refused() {
    let dir = fixture("missing", &[("build.txt", text("order = nowhere.xml\n"))]);
    assert_eq!(
        build(&dir),
        Err(BuildError::MissingEntry("nowhere.xml".to_owned()))
    );
}
