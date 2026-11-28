//! Test-only builder for the hostile and conformance fixtures under `corpus/src/<kind>/<fixture>/`
//! (contracts/corpus-and-xtask.md §1–§2). Each fixture directory becomes the exact bytes of one
//! file: a ZIP package with the `build.txt` keys applied, or a payload from `gen.txt` generators.
//!
//! Output is deterministic: every entry carries the fixed DOS time `1980-01-01 00:00` and DEFLATE
//! at level 6. Unlike the production `PackageWriter`, this builder may produce broken archives on
//! purpose, so it lives in the test-support crate only.
//!
//! A missing part defaults to an empty spreadsheet's part (`mimetype`, `content.xml`,
//! `styles.xml`, `meta.xml`); a missing `META-INF/manifest.xml` lists the parts present.

use crc32fast::hash as crc32;
use miniz_oxide::deflate::compress_to_vec;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::path::Path;

/// DOS date 1980-01-01 in the high 16 bits, time 00:00 in the low 16 bits.
pub const DOS_TIME: u32 = 0x0021_0000;
const MIMETYPE: &str = "application/vnd.oasis.opendocument.spreadsheet";
const BUILD_FILE: &str = "build.txt";
const GEN_FILE: &str = "gen.txt";
const CONTENT: &str = "content.xml";
const MANIFEST: &str = "META-INF/manifest.xml";
const CONTENT_TYPES: &str = "[Content_Types].xml";
const NS: &str = concat!(
    r#"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" "#,
    r#"xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" "#,
    r#"xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" "#,
    r#"xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" "#,
    r#"xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" "#,
    r#"xmlns:meta="urn:oasis:names:tc:opendocument:xmlns:meta:1.0" "#,
    r#"xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0""#,
);

/// Why a fixture directory could not be built.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BuildError {
    /// A file in the fixture could not be read.
    Io { path: String, reason: String },
    /// A `build.txt` or `gen.txt` line with an unknown key, generator, or malformed argument.
    Syntax {
        file: &'static str,
        line: usize,
        reason: String,
    },
    /// A key names an entry the fixture does not produce.
    MissingEntry(String),
    /// A generator or size that does not fit the 32-bit ZIP fields.
    TooLarge,
}

impl fmt::Display for BuildError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, reason } => write!(f, "cannot read {path}: {reason}"),
            Self::Syntax { file, line, reason } => write!(f, "{file}:{line}: {reason}"),
            Self::MissingEntry(name) => write!(f, "no entry named {name:?} to apply a key to"),
            Self::TooLarge => write!(f, "fixture exceeds the 32-bit ZIP limits"),
        }
    }
}

impl std::error::Error for BuildError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Method {
    Stored,
    Deflate,
}

/// The `build.txt` keys (contracts/corpus-and-xtask.md §1).
#[derive(Default)]
struct BuildSpec {
    order: Vec<String>,
    methods: BTreeMap<String, Method>,
    extras: BTreeMap<String, Vec<u8>>,
    encrypted: BTreeSet<String>,
    truncate: Option<usize>,
    /// Entry → file whose bytes are stored under the entry, with the original CRC.
    overrides: BTreeMap<String, String>,
    /// The whole output is this file, byte for byte (for files that are not packages).
    raw: Option<String>,
}

/// The `gen.txt` generators (contracts/corpus-and-xtask.md §1).
#[derive(Debug, PartialEq, Eq)]
enum Generator {
    /// One highly compressible XML comment of `bytes` characters in `entry`.
    Bomb { entry: String, bytes: usize },
    /// `depth` nested elements in `entry`.
    Deep { entry: String, depth: usize },
    /// `sheet` with `col` empty columns, then `count` empty columns repeated past the grid edge.
    RepeatPastGrid {
        sheet: String,
        col: usize,
        count: usize,
    },
    /// Sheet "Cells" holding `count` populated number cells.
    Cells(usize),
    /// Sheet "Long" with one text cell of `chars` characters.
    LongText(usize),
    /// Sheet "Chain": A1 is "a" and each later row doubles the one above, `rows` rows in all.
    ConcatChain(usize),
    /// `count` empty sheets named "Sheet1" onwards.
    Sheets(usize),
    /// A compound file (the whole output) with one stream.
    Cfb { encrypted_package: bool },
}

/// Builds the bytes of the fixture in `dir`.
pub fn build(dir: &Path) -> Result<Vec<u8>, BuildError> {
    let spec = match read_optional(dir, BUILD_FILE)? {
        Some(text) => parse_build(&text)?,
        None => BuildSpec::default(),
    };
    let generators = match read_optional(dir, GEN_FILE)? {
        Some(text) => parse_gen(&text)?,
        None => Vec::new(),
    };
    if let Some(raw) = &spec.raw {
        return read_file(&dir.join(raw));
    }
    for generator in &generators {
        if let Generator::Cfb { encrypted_package } = generator {
            let stream = if *encrypted_package {
                "EncryptedPackage"
            } else {
                "Workbook"
            };
            return Ok(compound_file(stream));
        }
    }

    let override_files: BTreeSet<String> = spec.overrides.values().cloned().collect();
    let mut parts = read_tree(dir, &override_files)?;
    for generator in &generators {
        if let Some((entry, xml)) = generator.render() {
            parts.insert(entry, xml.into_bytes());
        }
    }
    // A source with `[Content_Types].xml` is an OOXML package: it gets no OpenDocument parts.
    if !parts.contains_key(CONTENT_TYPES) {
        add_default_parts(&mut parts);
    }

    let order = entry_order(&spec.order, &parts)?;
    let mut entries = Vec::new();
    for name in &order {
        let source = parts.get(name).cloned().unwrap_or_default();
        let data = match spec.overrides.get(name) {
            Some(file) => read_file(&dir.join(file))?,
            None => source.clone(),
        };
        let method = spec
            .methods
            .get(name)
            .copied()
            .unwrap_or(if name == "mimetype" {
                Method::Stored
            } else {
                Method::Deflate
            });
        let stored = match method {
            Method::Stored => data.clone(),
            Method::Deflate => compress_to_vec(&data, 6),
        };
        entries.push(Entry {
            name: name.clone(),
            method,
            encrypted: spec.encrypted.contains(name),
            crc: crc32(&source),
            size: data.len(),
            stored,
            extra: spec.extras.get(name).cloned().unwrap_or_default(),
        });
    }
    let mut out = write_zip(&entries)?;
    if let Some(len) = spec.truncate {
        out.truncate(len);
    }
    Ok(out)
}

impl Generator {
    /// The XML part this generator writes, as `(entry, document)`. `Cfb` writes no part.
    fn render(&self) -> Option<(String, String)> {
        match self {
            Self::Bomb { entry, bytes } => Some((
                entry.clone(),
                content_xml(&format!("<!--{}-->", "a".repeat(*bytes)), ""),
            )),
            Self::Deep { entry, depth } => Some((
                entry.clone(),
                content_xml(
                    &format!("{}{}", "<d>".repeat(*depth), "</d>".repeat(*depth)),
                    "",
                ),
            )),
            Self::RepeatPastGrid { sheet, col, count } => {
                let lead = if *col > 0 {
                    format!(r#"<table:table-cell table:number-columns-repeated="{col}"/>"#)
                } else {
                    String::new()
                };
                let body = format!(
                    r#"<table:table table:name="{sheet}"><table:table-row>{lead}<table:table-cell table:number-columns-repeated="{count}"/></table:table-row></table:table>"#
                );
                Some((CONTENT.to_owned(), content_xml("", &body)))
            }
            Self::Cells(count) => {
                let mut rows = String::new();
                let mut left = *count;
                while left > 0 {
                    let width = left.min(1000);
                    rows.push_str(&format!(
                        r#"<table:table-row><table:table-cell office:value-type="float" office:value="1" table:number-columns-repeated="{width}"/></table:table-row>"#
                    ));
                    left -= width;
                }
                let body = format!(r#"<table:table table:name="Cells">{rows}</table:table>"#);
                Some((CONTENT.to_owned(), content_xml("", &body)))
            }
            Self::LongText(chars) => {
                let body = format!(
                    r#"<table:table table:name="Long"><table:table-row><table:table-cell office:value-type="string"><text:p>{}</text:p></table:table-cell></table:table-row></table:table>"#,
                    "a".repeat(*chars)
                );
                Some((CONTENT.to_owned(), content_xml("", &body)))
            }
            Self::ConcatChain(rows) => {
                let mut body = String::from(r#"<table:table table:name="Chain">"#);
                for row in 1..=*rows {
                    let cell = if row == 1 {
                        r#"<table:table-cell office:value-type="string"><text:p>a</text:p></table:table-cell>"#
                            .to_owned()
                    } else {
                        let prev = row - 1;
                        format!(
                            r#"<table:table-cell table:formula="of:=[.A{prev}]&amp;[.A{prev}]"/>"#
                        )
                    };
                    body.push_str(&format!("<table:table-row>{cell}</table:table-row>"));
                }
                body.push_str("</table:table>");
                Some((CONTENT.to_owned(), content_xml("", &body)))
            }
            Self::Sheets(count) => {
                let body: String = (1..=*count)
                    .map(|i| format!(r#"<table:table table:name="Sheet{i}"/>"#))
                    .collect();
                Some((CONTENT.to_owned(), content_xml("", &body)))
            }
            Self::Cfb { .. } => None,
        }
    }
}

/// The `content.xml` document around an automatic-styles payload and a spreadsheet payload.
fn content_xml(automatic: &str, spreadsheet: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content {NS} office:version="1.3"><office:automatic-styles>{automatic}</office:automatic-styles><office:body><office:spreadsheet>{spreadsheet}</office:spreadsheet></office:body></office:document-content>"#
    )
}

const STYLES: &str = concat!(
    r#"<?xml version="1.0" encoding="UTF-8"?>"#,
    "\n",
    r#"<office:document-styles xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" office:version="1.3"><office:styles/><office:master-styles/></office:document-styles>"#,
);

const META: &str = concat!(
    r#"<?xml version="1.0" encoding="UTF-8"?>"#,
    "\n",
    r#"<office:document-meta xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:meta="urn:oasis:names:tc:opendocument:xmlns:meta:1.0" office:version="1.3"><office:meta/></office:document-meta>"#,
);

/// Fills in the spreadsheet parts a fixture leaves out, and a manifest listing what is present.
fn add_default_parts(parts: &mut BTreeMap<String, Vec<u8>>) {
    parts
        .entry("mimetype".to_owned())
        .or_insert_with(|| MIMETYPE.as_bytes().to_vec());
    parts
        .entry(CONTENT.to_owned())
        .or_insert_with(|| content_xml("", r#"<table:table table:name="Sheet1"/>"#).into_bytes());
    parts
        .entry("styles.xml".to_owned())
        .or_insert_with(|| STYLES.as_bytes().to_vec());
    parts
        .entry("meta.xml".to_owned())
        .or_insert_with(|| META.as_bytes().to_vec());
    if !parts.contains_key(MANIFEST) {
        let mut xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<manifest:manifest {NS} manifest:version="1.3"><manifest:file-entry manifest:full-path="/" manifest:media-type="{MIMETYPE}" manifest:version="1.3"/>"#
        );
        for name in parts.keys().filter(|name| *name != "mimetype") {
            xml.push_str(&format!(
                r#"<manifest:file-entry manifest:full-path="{name}" manifest:media-type="text/xml"/>"#
            ));
        }
        xml.push_str("</manifest:manifest>");
        parts.insert(MANIFEST.to_owned(), xml.into_bytes());
    }
}

/// `order` first, then the remaining parts with `mimetype` leading and the rest sorted.
fn entry_order(
    listed: &[String],
    parts: &BTreeMap<String, Vec<u8>>,
) -> Result<Vec<String>, BuildError> {
    let mut order = Vec::new();
    for name in listed {
        if !parts.contains_key(name) {
            return Err(BuildError::MissingEntry(name.clone()));
        }
        order.push(name.clone());
    }
    if parts.contains_key("mimetype") && !order.iter().any(|name| name == "mimetype") {
        order.push("mimetype".to_owned());
    }
    for name in parts.keys() {
        if !order.contains(name) {
            order.push(name.clone());
        }
    }
    Ok(order)
}

struct Entry {
    name: String,
    method: Method,
    encrypted: bool,
    crc: u32,
    size: usize,
    stored: Vec<u8>,
    extra: Vec<u8>,
}

/// Serialises entries as a ZIP archive with local headers, a central directory, and an end record.
fn write_zip(entries: &[Entry]) -> Result<Vec<u8>, BuildError> {
    const LOCAL_SIG: u32 = 0x0403_4b50;
    const CENTRAL_SIG: u32 = 0x0201_4b50;
    const EOCD_SIG: u32 = 0x0605_4b50;
    const VERSION: u16 = 20;
    const FLAG_ENCRYPTED: u16 = 0x0001;
    const FLAG_UTF8: u16 = 0x0800;
    let time = (DOS_TIME & 0xFFFF) as u16;
    let date = (DOS_TIME >> 16) as u16;

    let mut out = Vec::new();
    let mut central = Vec::new();
    for entry in entries {
        let offset = u32_of(out.len())?;
        let name = entry.name.as_bytes();
        let mut flags = if name.is_ascii() { 0 } else { FLAG_UTF8 };
        if entry.encrypted {
            flags |= FLAG_ENCRYPTED;
        }
        let method = match entry.method {
            Method::Stored => 0u16,
            Method::Deflate => 8u16,
        };
        let csize = u32_of(entry.stored.len())?;
        let usize_ = u32_of(entry.size)?;
        let name_len = u16_of(name.len())?;
        let extra_len = u16_of(entry.extra.len())?;

        push_u32(&mut out, LOCAL_SIG);
        push_u16(&mut out, VERSION);
        push_u16(&mut out, flags);
        push_u16(&mut out, method);
        push_u16(&mut out, time);
        push_u16(&mut out, date);
        push_u32(&mut out, entry.crc);
        push_u32(&mut out, csize);
        push_u32(&mut out, usize_);
        push_u16(&mut out, name_len);
        push_u16(&mut out, extra_len);
        out.extend_from_slice(name);
        out.extend_from_slice(&entry.extra);
        out.extend_from_slice(&entry.stored);

        push_u32(&mut central, CENTRAL_SIG);
        push_u16(&mut central, VERSION);
        push_u16(&mut central, VERSION);
        push_u16(&mut central, flags);
        push_u16(&mut central, method);
        push_u16(&mut central, time);
        push_u16(&mut central, date);
        push_u32(&mut central, entry.crc);
        push_u32(&mut central, csize);
        push_u32(&mut central, usize_);
        push_u16(&mut central, name_len);
        for _ in 0..4 {
            push_u16(&mut central, 0); // extra length, comment length, disk, internal attributes
        }
        push_u32(&mut central, 0); // external attributes
        push_u32(&mut central, offset);
        central.extend_from_slice(name);
    }

    let cd_offset = u32_of(out.len())?;
    let count = u16_of(entries.len())?;
    let cd_size = u32_of(central.len())?;
    out.extend_from_slice(&central);
    push_u32(&mut out, EOCD_SIG);
    push_u16(&mut out, 0);
    push_u16(&mut out, 0);
    push_u16(&mut out, count);
    push_u16(&mut out, count);
    push_u32(&mut out, cd_size);
    push_u32(&mut out, cd_offset);
    push_u16(&mut out, 0);
    Ok(out)
}

/// A minimal compound-file header with one stream named `stream` in UTF-16LE.
fn compound_file(stream: &str) -> Vec<u8> {
    let mut bytes = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    bytes.extend([0u8; 56]);
    bytes.extend(stream.encode_utf16().flat_map(u16::to_le_bytes));
    bytes
}

/// Reads `build.txt`: one `key = value` per line, `#` starts a comment.
fn parse_build(text: &str) -> Result<BuildSpec, BuildError> {
    let mut spec = BuildSpec::default();
    for (index, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let at = |reason: String| BuildError::Syntax {
            file: BUILD_FILE,
            line: index + 1,
            reason,
        };
        let (key, value) = line
            .split_once('=')
            .ok_or_else(|| at("expected `key = value`".to_owned()))?;
        let (key, value) = (key.trim(), value.trim());
        match key {
            "order" => {
                spec.order = value
                    .split(',')
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                    .map(str::to_owned)
                    .collect();
            }
            "truncate" => {
                spec.truncate = Some(parse_count(value).map_err(at)?);
            }
            "raw" => spec.raw = Some(value.to_owned()),
            _ => {
                if let Some(entry) = key.strip_prefix("method.") {
                    let method = match value {
                        "stored" => Method::Stored,
                        "deflate" => Method::Deflate,
                        other => return Err(at(format!("unknown method {other:?}"))),
                    };
                    spec.methods.insert(entry.to_owned(), method);
                } else if let Some(entry) = key.strip_prefix("extra.") {
                    spec.extras
                        .insert(entry.to_owned(), parse_hex(value).map_err(at)?);
                } else if let Some(entry) = key.strip_prefix("encrypt-flag.") {
                    if value != "true" {
                        return Err(at("encrypt-flag takes only `true`".to_owned()));
                    }
                    spec.encrypted.insert(entry.to_owned());
                } else if let Some(entry) = key.strip_prefix("raw-override.") {
                    spec.overrides.insert(entry.to_owned(), value.to_owned());
                } else {
                    return Err(at(format!("unknown key {key:?}")));
                }
            }
        }
    }
    Ok(spec)
}

/// Reads `gen.txt`: one generator per line, arguments separated by spaces.
fn parse_gen(text: &str) -> Result<Vec<Generator>, BuildError> {
    let mut out = Vec::new();
    for (index, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let at = |reason: String| BuildError::Syntax {
            file: GEN_FILE,
            line: index + 1,
            reason,
        };
        let words: Vec<&str> = line.split_whitespace().collect();
        let generator = match words.as_slice() {
            ["bomb", entry, bytes] => Generator::Bomb {
                entry: (*entry).to_owned(),
                bytes: parse_count(bytes).map_err(at)?,
            },
            ["deep", entry, depth] => Generator::Deep {
                entry: (*entry).to_owned(),
                depth: parse_count(depth).map_err(at)?,
            },
            ["repeat-past-grid", sheet, col, count] => Generator::RepeatPastGrid {
                sheet: (*sheet).to_owned(),
                col: parse_count(col).map_err(at)?,
                count: parse_count(count).map_err(at)?,
            },
            ["cells", count] => Generator::Cells(parse_count(count).map_err(at)?),
            ["long-text", chars] => Generator::LongText(parse_count(chars).map_err(at)?),
            ["concat-chain", rows] => Generator::ConcatChain(parse_count(rows).map_err(at)?),
            ["sheets", count] => Generator::Sheets(parse_count(count).map_err(at)?),
            ["cfb", "plain"] => Generator::Cfb {
                encrypted_package: false,
            },
            ["cfb", "encrypted-package"] => Generator::Cfb {
                encrypted_package: true,
            },
            _ => return Err(at(format!("unknown generator {line:?}"))),
        };
        out.push(generator);
    }
    Ok(out)
}

fn parse_count(text: &str) -> Result<usize, String> {
    text.parse::<usize>()
        .map_err(|_| format!("expected a count, got {text:?}"))
}

fn parse_hex(text: &str) -> Result<Vec<u8>, String> {
    if !text.len().is_multiple_of(2) {
        return Err(format!("odd-length hex {text:?}"));
    }
    text.as_bytes()
        .chunks(2)
        .map(|pair| {
            std::str::from_utf8(pair)
                .ok()
                .and_then(|digits| u8::from_str_radix(digits, 16).ok())
                .ok_or_else(|| format!("bad hex in {text:?}"))
        })
        .collect()
}

/// Every regular file under `root` except the build files and override sources, by its
/// `/`-separated path relative to `root`.
fn read_tree(
    root: &Path,
    override_files: &BTreeSet<String>,
) -> Result<BTreeMap<String, Vec<u8>>, BuildError> {
    let mut out = BTreeMap::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for item in read_dir(&dir)? {
            let path = item.path();
            if path.is_dir() {
                pending.push(path);
                continue;
            }
            let name = relative_name(root, &path)?;
            if name == BUILD_FILE || name == GEN_FILE || override_files.contains(&name) {
                continue;
            }
            let bytes = read_file(&path)?;
            out.insert(name, bytes);
        }
    }
    Ok(out)
}

fn relative_name(root: &Path, path: &Path) -> Result<String, BuildError> {
    let relative = path.strip_prefix(root).map_err(|_| BuildError::Io {
        path: path.display().to_string(),
        reason: "outside the fixture".to_owned(),
    })?;
    let mut parts = Vec::new();
    for component in relative.components() {
        let text = component
            .as_os_str()
            .to_str()
            .ok_or_else(|| BuildError::Io {
                path: path.display().to_string(),
                reason: "name is not UTF-8".to_owned(),
            })?;
        parts.push(text);
    }
    Ok(parts.join("/"))
}

fn read_dir(dir: &Path) -> Result<Vec<fs::DirEntry>, BuildError> {
    let io = |reason: std::io::Error| BuildError::Io {
        path: dir.display().to_string(),
        reason: reason.to_string(),
    };
    fs::read_dir(dir)
        .map_err(io)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(io)
}

fn read_optional(dir: &Path, name: &str) -> Result<Option<String>, BuildError> {
    let path = dir.join(name);
    if !path.is_file() {
        return Ok(None);
    }
    let bytes = read_file(&path)?;
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| BuildError::Io {
            path: path.display().to_string(),
            reason: "not UTF-8".to_owned(),
        })
}

fn read_file(path: &Path) -> Result<Vec<u8>, BuildError> {
    fs::read(path).map_err(|reason| BuildError::Io {
        path: path.display().to_string(),
        reason: reason.to_string(),
    })
}

fn u32_of(value: usize) -> Result<u32, BuildError> {
    u32::try_from(value).map_err(|_| BuildError::TooLarge)
}

fn u16_of(value: usize) -> Result<u16, BuildError> {
    u16::try_from(value).map_err(|_| BuildError::TooLarge)
}

fn push_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn push_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}
