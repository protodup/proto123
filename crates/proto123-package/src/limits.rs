//! Read limits and the decompression budget shared by every part read from one package
//! (FR-030, research R20, data-model `ReadLimits` and `Budget`).

use crate::error::{LimitKind, PackageError};

/// Ceilings for one read. `Default` holds the contract values; hosts never choose their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadLimits {
    pub input_bytes: u64,
    pub decompressed_bytes: u64,
    pub xml_depth: u32,
    pub zip_entries: usize,
    pub sheets: usize,
    pub cells: u64,
    /// Code points in one text cell.
    pub text_chars: usize,
}

impl Default for ReadLimits {
    fn default() -> Self {
        Self {
            input_bytes: 64 * 1024 * 1024,
            decompressed_bytes: 256 * 1024 * 1024,
            xml_depth: 128,
            zip_entries: 4096,
            sheets: 256,
            cells: 1_000_000,
            text_chars: 32_767,
        }
    }
}

/// Decompressed bytes that may still be produced from one package.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Budget {
    remaining: u64,
}

impl Budget {
    pub fn new(bytes: u64) -> Self {
        Self { remaining: bytes }
    }

    pub fn remaining(&self) -> u64 {
        self.remaining
    }

    /// Spends `bytes`, or fails with `Limit(Decompressed)` without spending anything.
    pub(crate) fn take(&mut self, bytes: u64) -> Result<(), PackageError> {
        self.remaining = self
            .remaining
            .checked_sub(bytes)
            .ok_or(PackageError::Limit(LimitKind::Decompressed))?;
        Ok(())
    }
}
