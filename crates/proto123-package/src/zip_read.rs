//! ZIP reader (research R2). The central directory is the source of truth; local headers are
//! checked against it. STORED and DEFLATE entries only; encryption, other methods, multi-disk
//! archives, duplicate names, overlapping or out-of-file entries, and too many entries are
//! refused. Inflate stops at the shared budget.

use crate::bytes::{slice, u16_at, u32_at, u64_at};
use crate::error::{LimitKind, PackageError};
use crate::limits::{Budget, ReadLimits};
use std::collections::HashMap;

const LOCAL_SIG: u32 = 0x0403_4b50;
const CENTRAL_SIG: u32 = 0x0201_4b50;
const EOCD_SIG: u32 = 0x0605_4b50;
const EOCD64_SIG: u32 = 0x0606_4b50;
const LOCATOR_SIG: u32 = 0x0706_4b50;
const EOCD_LEN: usize = 22;
const CENTRAL_LEN: usize = 46;
const LOCAL_LEN: usize = 30;
const LOCATOR_LEN: usize = 20;
const FLAG_ENCRYPTED: u16 = 0x0001;
const METHOD_STORED: u16 = 0;
const METHOD_DEFLATE: u16 = 8;
const ZIP64_EXTRA_ID: u16 = 0x0001;

/// The first local header of an archive, as the `.ods` mimetype rules need it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalHeader {
    pub name: String,
    pub method: u16,
    pub extra_len: u16,
}

#[derive(Clone, Debug)]
struct Entry {
    name: String,
    method: u16,
    compressed: usize,
    size: u64,
    crc: u32,
    local_offset: usize,
    /// Bytes the local header and data occupy, at least; used for the overlap check.
    extent: usize,
}

/// An opened archive. Borrows the input bytes; nothing is inflated until a part is read.
#[derive(Debug)]
pub struct Package<'a> {
    bytes: &'a [u8],
    entries: Vec<Entry>,
    index: HashMap<String, usize>,
}

impl<'a> Package<'a> {
    pub fn open(bytes: &'a [u8], limits: &ReadLimits) -> Result<Self, PackageError> {
        if bytes.len() as u64 > limits.input_bytes {
            return Err(PackageError::Limit(LimitKind::InputSize));
        }
        let eocd = find_end_record(bytes)?;
        if u16_at(bytes, eocd + 4)? != 0 || u16_at(bytes, eocd + 6)? != 0 {
            return Err(PackageError::Corrupt("multi-disk archive"));
        }
        let mut count = u64::from(u16_at(bytes, eocd + 10)?);
        let mut cd_size = u64::from(u32_at(bytes, eocd + 12)?);
        let mut cd_offset = u64::from(u32_at(bytes, eocd + 16)?);
        if count == 0xFFFF || cd_size == 0xFFFF_FFFF || cd_offset == 0xFFFF_FFFF {
            (count, cd_size, cd_offset) = zip64_end_record(bytes, eocd)?;
        }
        if count > limits.zip_entries as u64 {
            return Err(PackageError::TooManyEntries);
        }

        let cd_start = usize::try_from(cd_offset).map_err(|_| PackageError::Truncated)?;
        let cd_end = cd_offset
            .checked_add(cd_size)
            .ok_or(PackageError::Truncated)?;
        if cd_end > eocd as u64 {
            return Err(PackageError::Truncated);
        }

        let mut entries = Vec::new();
        let mut index = HashMap::new();
        let mut at = cd_start;
        for _ in 0..count {
            let (entry, tail) = read_central_entry(bytes, at)?;
            at += CENTRAL_LEN + tail;
            if index.insert(entry.name.clone(), entries.len()).is_some() {
                return Err(PackageError::DuplicateEntry);
            }
            entries.push(entry);
        }
        if at as u64 > cd_end {
            return Err(PackageError::Corrupt("central directory size"));
        }
        check_layout(&entries, eocd)?;
        Ok(Self {
            bytes,
            entries,
            index,
        })
    }

    /// The header at offset zero, which the `.ods` mimetype rules inspect. `None` when the
    /// archive does not start with a local header.
    pub fn first_local(&self) -> Option<LocalHeader> {
        let header = slice(self.bytes, 0, LOCAL_LEN).ok()?;
        if u32_at(header, 0).ok()? != LOCAL_SIG {
            return None;
        }
        let name_len = usize::from(u16_at(header, 26).ok()?);
        let name = slice(self.bytes, LOCAL_LEN, name_len).ok()?;
        Some(LocalHeader {
            name: std::str::from_utf8(name).ok()?.to_owned(),
            method: u16_at(header, 8).ok()?,
            extra_len: u16_at(header, 28).ok()?,
        })
    }

    /// Names of every entry, in central-directory order.
    pub fn names(&self) -> impl Iterator<Item = &str> + '_ {
        self.entries.iter().map(|entry| entry.name.as_str())
    }

    /// Reads and verifies one part. Inflate stops, with `Limit(Decompressed)`, at the budget.
    pub fn read(&self, name: &str, budget: &mut Budget) -> Result<Vec<u8>, PackageError> {
        let entry = self
            .index
            .get(name)
            .and_then(|&i| self.entries.get(i))
            .ok_or_else(|| PackageError::MissingPart(name.to_owned()))?;

        let header = slice(self.bytes, entry.local_offset, LOCAL_LEN)?;
        if u32_at(header, 0)? != LOCAL_SIG {
            return Err(PackageError::Corrupt("local header"));
        }
        let data_at = entry.local_offset
            + LOCAL_LEN
            + usize::from(u16_at(header, 26)?)
            + usize::from(u16_at(header, 28)?);
        let data = slice(self.bytes, data_at, entry.compressed)?;

        let out = match entry.method {
            METHOD_STORED => {
                budget.take(data.len() as u64)?;
                data.to_vec()
            }
            METHOD_DEFLATE => {
                let limit = usize::try_from(budget.remaining()).unwrap_or(usize::MAX);
                let out = miniz_oxide::inflate::decompress_to_vec_with_limit(data, limit).map_err(
                    |e| match e.status {
                        miniz_oxide::inflate::TINFLStatus::HasMoreOutput => {
                            PackageError::Limit(LimitKind::Decompressed)
                        }
                        _ => PackageError::Corrupt("deflate stream"),
                    },
                )?;
                budget.take(out.len() as u64)?;
                out
            }
            other => return Err(PackageError::UnsupportedCompression(other)),
        };
        if out.len() as u64 != entry.size {
            return Err(PackageError::Corrupt("entry size"));
        }
        if crc32fast::hash(&out) != entry.crc {
            return Err(PackageError::Corrupt("CRC-32 mismatch"));
        }
        Ok(out)
    }
}

/// Offset of the end-of-central-directory record: the last one whose comment length reaches the
/// end of the input exactly.
fn find_end_record(bytes: &[u8]) -> Result<usize, PackageError> {
    if bytes.len() < EOCD_LEN {
        return Err(PackageError::NotZip);
    }
    let last = bytes.len() - EOCD_LEN;
    let first = last.saturating_sub(0xFFFF);
    for at in (first..=last).rev() {
        if u32_at(bytes, at)? == EOCD_SIG {
            let comment = usize::from(u16_at(bytes, at + 20)?);
            if at + EOCD_LEN + comment == bytes.len() {
                return Ok(at);
            }
        }
    }
    if u32_at(bytes, 0)? == LOCAL_SIG {
        Err(PackageError::Truncated)
    } else {
        Err(PackageError::NotZip)
    }
}

/// Count, central directory size, and offset from the ZIP64 end record (used when a 32-bit
/// field is saturated).
fn zip64_end_record(bytes: &[u8], eocd: usize) -> Result<(u64, u64, u64), PackageError> {
    let locator_at = eocd
        .checked_sub(LOCATOR_LEN)
        .ok_or(PackageError::Corrupt("zip64 locator missing"))?;
    if u32_at(bytes, locator_at)? != LOCATOR_SIG {
        return Err(PackageError::Corrupt("zip64 locator missing"));
    }
    let record =
        usize::try_from(u64_at(bytes, locator_at + 8)?).map_err(|_| PackageError::Truncated)?;
    if u32_at(bytes, record)? != EOCD64_SIG {
        return Err(PackageError::Corrupt("zip64 end record"));
    }
    Ok((
        u64_at(bytes, record + 32)?,
        u64_at(bytes, record + 40)?,
        u64_at(bytes, record + 48)?,
    ))
}

/// Parses the central entry at `at`. Returns the entry and the length of its variable-size tail
/// (name, extra, comment), so the caller can advance past it.
fn read_central_entry(bytes: &[u8], at: usize) -> Result<(Entry, usize), PackageError> {
    let header = slice(bytes, at, CENTRAL_LEN)?;
    if u32_at(header, 0)? != CENTRAL_SIG {
        return Err(PackageError::Corrupt("central directory entry"));
    }
    let flags = u16_at(header, 8)?;
    let method = u16_at(header, 10)?;
    let crc = u32_at(header, 16)?;
    let mut compressed = u64::from(u32_at(header, 20)?);
    let mut size = u64::from(u32_at(header, 24)?);
    let name_len = usize::from(u16_at(header, 28)?);
    let extra_len = usize::from(u16_at(header, 30)?);
    let comment_len = usize::from(u16_at(header, 32)?);
    let mut local_offset = u64::from(u32_at(header, 42)?);

    let name_bytes = slice(bytes, at + CENTRAL_LEN, name_len)?;
    let extra = slice(bytes, at + CENTRAL_LEN + name_len, extra_len)?;
    let tail = name_len + extra_len + comment_len;

    if flags & FLAG_ENCRYPTED != 0 {
        return Err(PackageError::Encrypted);
    }
    if method != METHOD_STORED && method != METHOD_DEFLATE {
        return Err(PackageError::UnsupportedCompression(method));
    }
    apply_zip64_extra(extra, &mut size, &mut compressed, &mut local_offset)?;

    let name = std::str::from_utf8(name_bytes)
        .map_err(|_| PackageError::Corrupt("entry name"))?
        .to_owned();
    let compressed = usize::try_from(compressed).map_err(|_| PackageError::Truncated)?;
    let local_offset = usize::try_from(local_offset).map_err(|_| PackageError::Truncated)?;
    let extent = LOCAL_LEN
        .saturating_add(name_len)
        .saturating_add(compressed);
    Ok((
        Entry {
            name,
            method,
            compressed,
            size,
            crc,
            local_offset,
            extent,
        },
        tail,
    ))
}

/// Takes the ZIP64 values, in order, for each 32-bit field that is saturated.
fn apply_zip64_extra(
    mut extra: &[u8],
    size: &mut u64,
    compressed: &mut u64,
    local_offset: &mut u64,
) -> Result<(), PackageError> {
    let saturated_size = *size == 0xFFFF_FFFF;
    let saturated_csize = *compressed == 0xFFFF_FFFF;
    let saturated_offset = *local_offset == 0xFFFF_FFFF;
    while extra.len() >= 4 {
        let id = u16_at(extra, 0)?;
        let len = usize::from(u16_at(extra, 2)?);
        let body = slice(extra, 4, len)?;
        if id == ZIP64_EXTRA_ID {
            let mut at = 0;
            let mut take = |flag: bool, field: &mut u64| -> Result<(), PackageError> {
                if flag {
                    *field = u64_at(body, at)?;
                    at += 8;
                }
                Ok(())
            };
            take(saturated_size, size)?;
            take(saturated_csize, compressed)?;
            take(saturated_offset, local_offset)?;
        }
        extra = extra.get(4 + len..).ok_or(PackageError::Truncated)?;
    }
    Ok(())
}

/// Refuses entries whose local headers fall outside the file or overlap each other.
fn check_layout(entries: &[Entry], eocd: usize) -> Result<(), PackageError> {
    let mut spans: Vec<(usize, usize)> = Vec::with_capacity(entries.len());
    for entry in entries {
        if entry.local_offset.saturating_add(LOCAL_LEN) > eocd {
            return Err(PackageError::Corrupt("entry outside the file"));
        }
        spans.push((entry.local_offset, entry.extent));
    }
    spans.sort_unstable();
    for pair in spans.windows(2) {
        let [(start, extent), (next, _)] = pair else {
            continue;
        };
        if start.saturating_add(*extent) > *next {
            return Err(PackageError::Corrupt("overlapping entries"));
        }
    }
    Ok(())
}
