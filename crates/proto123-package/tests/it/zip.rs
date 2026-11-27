//! ZIP writer and reader contract (T044; research R2, data-model `Package`, `PackageWriter`).
//! Archives that the writer cannot produce are built here by hand so every reader guard is
//! exercised with an exact byte layout.

use proto123_package::{Budget, LimitKind, Package, PackageError, PackageWriter, ReadLimits};

/// Packed DOS date (high 16 bits) and time (low 16 bits) used for every writer test.
const DOS_TIME: u32 = 0x5A21_6000;

const LOCAL_SIG: u32 = 0x0403_4b50;
const CENTRAL_SIG: u32 = 0x0201_4b50;
const EOCD_SIG: u32 = 0x0605_4b50;
const DESCRIPTOR_SIG: u32 = 0x0807_4b50;
const FLAG_ENCRYPTED: u16 = 0x0001;
const FLAG_DESCRIPTOR: u16 = 0x0008;

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

fn push_u16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn push_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

/// One entry of a hand-built archive. Every field defaults to the honest value; a test changes
/// only the field it wants to break.
#[derive(Clone)]
struct Raw {
    name: String,
    method: u16,
    flags: u16,
    /// Bytes stored after the local header (compressed for method 8).
    payload: Vec<u8>,
    /// Uncompressed length.
    size: u32,
    crc: u32,
    /// Local header and central sizes are zero; the real values follow the data (bit 3).
    descriptor: bool,
    /// Central sizes are 0xFFFF_FFFF and the real values sit in a ZIP64 extra field.
    zip64: bool,
    /// Central offset, when it should differ from where the local header really is.
    offset: Option<u32>,
}

impl Raw {
    fn stored(name: &str, data: &[u8]) -> Self {
        Self {
            name: name.to_owned(),
            method: 0,
            flags: 0,
            payload: data.to_vec(),
            size: data.len() as u32,
            crc: crc32fast::hash(data),
            descriptor: false,
            zip64: false,
            offset: None,
        }
    }

    fn deflated(name: &str, data: &[u8]) -> Self {
        Self {
            method: 8,
            payload: miniz_oxide::deflate::compress_to_vec(data, 6),
            ..Self::stored(name, data)
        }
    }
}

/// Lays out local headers, data, central directory, and end record exactly as given.
fn archive(entries: &[Raw]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for e in entries {
        let offset = out.len() as u32;
        let flags = e.flags | if e.descriptor { FLAG_DESCRIPTOR } else { 0 };
        let (local_crc, local_csize, local_size) = if e.descriptor {
            (0, 0, 0)
        } else {
            (e.crc, e.payload.len() as u32, e.size)
        };

        push_u32(&mut out, LOCAL_SIG);
        push_u16(&mut out, 20);
        push_u16(&mut out, flags);
        push_u16(&mut out, e.method);
        push_u16(&mut out, 0);
        push_u16(&mut out, 0x21);
        push_u32(&mut out, local_crc);
        push_u32(&mut out, local_csize);
        push_u32(&mut out, local_size);
        push_u16(&mut out, e.name.len() as u16);
        push_u16(&mut out, 0);
        out.extend_from_slice(e.name.as_bytes());
        out.extend_from_slice(&e.payload);
        if e.descriptor {
            push_u32(&mut out, DESCRIPTOR_SIG);
            push_u32(&mut out, e.crc);
            push_u32(&mut out, e.payload.len() as u32);
            push_u32(&mut out, e.size);
        }

        let (csize_field, size_field, extra) = if e.zip64 {
            let mut extra = Vec::new();
            push_u16(&mut extra, 0x0001);
            push_u16(&mut extra, 16);
            extra.extend_from_slice(&u64::from(e.size).to_le_bytes());
            extra.extend_from_slice(&(e.payload.len() as u64).to_le_bytes());
            (0xFFFF_FFFF, 0xFFFF_FFFF, extra)
        } else {
            (e.payload.len() as u32, e.size, Vec::new())
        };
        push_u32(&mut central, CENTRAL_SIG);
        push_u16(&mut central, 20);
        push_u16(&mut central, 20);
        push_u16(&mut central, flags);
        push_u16(&mut central, e.method);
        push_u16(&mut central, 0);
        push_u16(&mut central, 0x21);
        push_u32(&mut central, e.crc);
        push_u32(&mut central, csize_field);
        push_u32(&mut central, size_field);
        push_u16(&mut central, e.name.len() as u16);
        push_u16(&mut central, extra.len() as u16);
        push_u16(&mut central, 0);
        push_u16(&mut central, 0);
        push_u16(&mut central, 0);
        push_u32(&mut central, 0);
        push_u32(&mut central, e.offset.unwrap_or(offset));
        central.extend_from_slice(e.name.as_bytes());
        central.extend_from_slice(&extra);
    }

    let cd_offset = out.len() as u32;
    let count = entries.len() as u16;
    out.extend_from_slice(&central);
    push_u32(&mut out, EOCD_SIG);
    push_u16(&mut out, 0);
    push_u16(&mut out, 0);
    push_u16(&mut out, count);
    push_u16(&mut out, count);
    push_u32(&mut out, central.len() as u32);
    push_u32(&mut out, cd_offset);
    push_u16(&mut out, 0);
    out
}

fn budget() -> Budget {
    Budget::new(ReadLimits::default().decompressed_bytes)
}

/// Opens the archive and reads one part, so a guard fails at whichever stage it lives in.
fn load(bytes: &[u8], name: &str) -> Result<Vec<u8>, PackageError> {
    let package = Package::open(bytes, &ReadLimits::default())?;
    package.read(name, &mut budget())
}

/// Local header names in file order, read straight from the writer's bytes.
fn local_names(bytes: &[u8]) -> Vec<String> {
    let mut names = Vec::new();
    let mut at = 0;
    while u32_at(bytes, at) == LOCAL_SIG {
        let name_len = usize::from(u16_at(bytes, at + 26));
        let extra_len = usize::from(u16_at(bytes, at + 28));
        let csize = u32_at(bytes, at + 18) as usize;
        let name_at = at + 30;
        names.push(String::from_utf8_lossy(&bytes[name_at..name_at + name_len]).into_owned());
        at = name_at + name_len + extra_len + csize;
    }
    names
}

fn sample_text() -> Vec<u8> {
    b"<office:document-content/>\n".repeat(64)
}

#[test]
fn stored_and_deflated_entries_round_trip() {
    let stored = b"application/vnd.oasis.opendocument.spreadsheet";
    let deflated = sample_text();

    let mut writer = PackageWriter::new();
    writer.add_stored("mimetype", stored);
    writer.add_deflated("content.xml", &deflated);
    let bytes = writer.finish(DOS_TIME);

    assert_eq!(load(&bytes, "mimetype").expect("stored entry"), stored);
    assert_eq!(
        load(&bytes, "content.xml").expect("deflated entry"),
        deflated
    );
}

#[test]
fn writer_output_is_byte_identical_for_the_same_dos_time() {
    let write = || {
        let mut writer = PackageWriter::new();
        writer.add_stored("mimetype", b"x");
        writer.add_deflated("content.xml", &sample_text());
        writer.finish(DOS_TIME)
    };
    assert_eq!(write(), write());
}

#[test]
fn writer_keeps_entry_order() {
    let mut writer = PackageWriter::new();
    writer.add_stored("mimetype", b"x");
    writer.add_deflated("META-INF/manifest.xml", b"<m/>");
    writer.add_deflated("meta.xml", b"<m/>");
    writer.add_deflated("content.xml", b"<c/>");
    let bytes = writer.finish(DOS_TIME);

    assert_eq!(
        local_names(&bytes),
        [
            "mimetype",
            "META-INF/manifest.xml",
            "meta.xml",
            "content.xml"
        ]
    );
}

#[test]
fn writer_adds_no_extra_fields_comments_or_data_descriptors() {
    let mut writer = PackageWriter::new();
    writer.add_stored("mimetype", b"x");
    writer.add_deflated("content.xml", &sample_text());
    let bytes = writer.finish(DOS_TIME);

    let mut at = 0;
    while u32_at(&bytes, at) == LOCAL_SIG {
        assert_eq!(u16_at(&bytes, at + 28), 0, "local extra field length");
        assert_eq!(
            u16_at(&bytes, at + 6) & FLAG_DESCRIPTOR,
            0,
            "data descriptor flag"
        );
        let csize = u32_at(&bytes, at + 18) as usize;
        at += 30 + usize::from(u16_at(&bytes, at + 26)) + csize;
    }

    let cd_offset = u32_at(&bytes, bytes.len() - 6) as usize;
    assert_eq!(u32_at(&bytes, cd_offset), CENTRAL_SIG);
    assert_eq!(
        u16_at(&bytes, cd_offset + 30),
        0,
        "central extra field length"
    );
    assert_eq!(u16_at(&bytes, cd_offset + 32), 0, "central comment length");
    assert_eq!(
        u16_at(&bytes, bytes.len() - 2),
        0,
        "end-of-central-directory comment"
    );
}

#[test]
fn reader_accepts_data_descriptors() {
    let data = sample_text();
    let mut entry = Raw::deflated("content.xml", &data);
    entry.descriptor = true;
    let bytes = archive(&[entry]);

    assert_eq!(load(&bytes, "content.xml").expect("descriptor entry"), data);
}

#[test]
fn reader_accepts_zip64_sizes_within_limits() {
    let data = sample_text();
    let mut entry = Raw::stored("content.xml", &data);
    entry.zip64 = true;
    let bytes = archive(&[entry]);

    assert_eq!(load(&bytes, "content.xml").expect("zip64 entry"), data);
}

#[test]
fn rejects_input_that_is_not_a_zip() {
    assert_eq!(
        load(b"this is plainly not an archive", "content.xml"),
        Err(PackageError::NotZip)
    );
}

#[test]
fn rejects_a_truncated_central_directory() {
    let bytes = archive(&[Raw::stored("a.xml", b"<a/>"), Raw::stored("b.xml", b"<b/>")]);
    let cd_offset = u32_at(&bytes, bytes.len() - 6) as usize;
    // Drop bytes from the middle of the central directory while the end record still declares
    // the full size.
    let mut cut = bytes[..cd_offset + 10].to_vec();
    cut.extend_from_slice(&bytes[bytes.len() - 22..]);

    assert_eq!(load(&cut, "a.xml"), Err(PackageError::Truncated));
}

#[test]
fn rejects_a_crc_mismatch() {
    let mut entry = Raw::stored("content.xml", b"<c/>");
    entry.crc ^= 0xDEAD_BEEF;
    let bytes = archive(&[entry]);

    assert!(matches!(
        load(&bytes, "content.xml"),
        Err(PackageError::Corrupt(_))
    ));
}

#[test]
fn rejects_an_encrypted_entry() {
    let mut entry = Raw::stored("content.xml", b"<c/>");
    entry.flags = FLAG_ENCRYPTED;
    let bytes = archive(&[entry]);

    assert_eq!(load(&bytes, "content.xml"), Err(PackageError::Encrypted));
}

#[test]
fn rejects_an_unsupported_compression_method() {
    let mut entry = Raw::stored("content.xml", b"<c/>");
    entry.method = 12; // bzip2
    let bytes = archive(&[entry]);

    assert_eq!(
        load(&bytes, "content.xml"),
        Err(PackageError::UnsupportedCompression(12))
    );
}

#[test]
fn rejects_duplicate_entry_names() {
    let bytes = archive(&[
        Raw::stored("content.xml", b"<a/>"),
        Raw::stored("content.xml", b"<b/>"),
    ]);

    assert_eq!(
        load(&bytes, "content.xml"),
        Err(PackageError::DuplicateEntry)
    );
}

#[test]
fn rejects_entries_that_overlap() {
    // The second central entry points at the first entry's local header, whose name differs.
    let mut second = Raw::stored("b.xml", b"<b/>");
    second.offset = Some(0);
    let bytes = archive(&[Raw::stored("a.xml", b"<a/>"), second]);

    assert!(matches!(
        load(&bytes, "b.xml"),
        Err(PackageError::Corrupt(_))
    ));
}

#[test]
fn rejects_entries_outside_the_file() {
    let mut entry = Raw::stored("a.xml", b"<a/>");
    entry.offset = Some(u32::MAX - 1);
    let bytes = archive(&[entry]);

    assert!(matches!(
        load(&bytes, "a.xml"),
        Err(PackageError::Corrupt(_) | PackageError::Truncated)
    ));
}

#[test]
fn rejects_more_than_4096_entries() {
    let entries: Vec<Raw> = (0..4097)
        .map(|i| Raw::stored(&format!("f{i}.xml"), b"<f/>"))
        .collect();
    let bytes = archive(&entries);

    assert_eq!(
        Package::open(&bytes, &ReadLimits::default()).map(|_| ()),
        Err(PackageError::TooManyEntries)
    );
}

#[test]
fn rejects_multi_disk_archives() {
    let mut bytes = archive(&[Raw::stored("a.xml", b"<a/>")]);
    // End record: disk number of this disk is at offset 4 from the record start.
    let eocd = bytes.len() - 22;
    bytes[eocd + 4] = 1;

    assert!(matches!(
        Package::open(&bytes, &ReadLimits::default()).map(|_| ()),
        Err(PackageError::Corrupt(_))
    ));
}

#[test]
fn a_highly_compressible_entry_stops_at_the_decompression_budget() {
    let zeros = vec![0u8; 8 * 1024 * 1024];
    let bytes = archive(&[Raw::deflated("bomb.xml", &zeros)]);
    let package = Package::open(&bytes, &ReadLimits::default()).expect("valid archive");

    let mut small = Budget::new(1024 * 1024);
    assert_eq!(
        package.read("bomb.xml", &mut small),
        Err(PackageError::Limit(LimitKind::Decompressed))
    );
}
