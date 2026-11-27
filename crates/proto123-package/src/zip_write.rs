//! ZIP writer (research R2, "Writer determinism"): entries in the order added, DEFLATE at level 6,
//! DOS time from the caller, no extra fields, comments, or data descriptors. The UTF-8 name flag
//! is set only for non-ASCII names.

use miniz_oxide::deflate::compress_to_vec;

const LOCAL_SIG: u32 = 0x0403_4b50;
const CENTRAL_SIG: u32 = 0x0201_4b50;
const EOCD_SIG: u32 = 0x0605_4b50;
const VERSION: u16 = 20;
const FLAG_UTF8: u16 = 0x0800;

struct Written {
    name: String,
    method: u16,
    crc: u32,
    size: u32,
    data: Vec<u8>,
}

#[derive(Default)]
pub struct PackageWriter {
    entries: Vec<Written>,
}

impl PackageWriter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_stored(&mut self, name: &str, data: &[u8]) {
        self.push(name, 0, data.to_vec(), data);
    }

    pub fn add_deflated(&mut self, name: &str, data: &[u8]) {
        self.push(name, 8, compress_to_vec(data, 6), data);
    }

    fn push(&mut self, name: &str, method: u16, stored: Vec<u8>, original: &[u8]) {
        self.entries.push(Written {
            name: name.to_owned(),
            method,
            crc: crc32fast::hash(original),
            size: original.len() as u32,
            data: stored,
        });
    }

    /// Serialises the archive. `dos_time` packs the DOS date in the high 16 bits and the DOS time
    /// in the low 16 bits.
    pub fn finish(self, dos_time: u32) -> Vec<u8> {
        let time = (dos_time & 0xFFFF) as u16;
        let date = (dos_time >> 16) as u16;
        let mut out = Vec::new();
        let mut central = Vec::new();
        for entry in &self.entries {
            let offset = out.len() as u32;
            let flags = if entry.name.is_ascii() { 0 } else { FLAG_UTF8 };
            let name = entry.name.as_bytes();
            let compressed = entry.data.len() as u32;

            push_u32(&mut out, LOCAL_SIG);
            push_u16(&mut out, VERSION);
            push_u16(&mut out, flags);
            push_u16(&mut out, entry.method);
            push_u16(&mut out, time);
            push_u16(&mut out, date);
            push_u32(&mut out, entry.crc);
            push_u32(&mut out, compressed);
            push_u32(&mut out, entry.size);
            push_u16(&mut out, name.len() as u16);
            push_u16(&mut out, 0);
            out.extend_from_slice(name);
            out.extend_from_slice(&entry.data);

            push_u32(&mut central, CENTRAL_SIG);
            push_u16(&mut central, VERSION);
            push_u16(&mut central, VERSION);
            push_u16(&mut central, flags);
            push_u16(&mut central, entry.method);
            push_u16(&mut central, time);
            push_u16(&mut central, date);
            push_u32(&mut central, entry.crc);
            push_u32(&mut central, compressed);
            push_u32(&mut central, entry.size);
            push_u16(&mut central, name.len() as u16);
            push_u16(&mut central, 0);
            push_u16(&mut central, 0);
            push_u16(&mut central, 0);
            push_u16(&mut central, 0);
            push_u32(&mut central, 0);
            push_u32(&mut central, offset);
            central.extend_from_slice(name);
        }

        let cd_offset = out.len() as u32;
        let count = self.entries.len() as u16;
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
}

fn push_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn push_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}
