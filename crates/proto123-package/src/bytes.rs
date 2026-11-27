//! Bounds-checked little-endian reads. Out-of-range access is `Truncated`, never a panic.

use crate::error::PackageError;

pub(crate) fn slice(bytes: &[u8], at: usize, len: usize) -> Result<&[u8], PackageError> {
    let end = at.checked_add(len).ok_or(PackageError::Truncated)?;
    bytes.get(at..end).ok_or(PackageError::Truncated)
}

fn array<const N: usize>(bytes: &[u8], at: usize) -> Result<[u8; N], PackageError> {
    <[u8; N]>::try_from(slice(bytes, at, N)?).map_err(|_| PackageError::Truncated)
}

pub(crate) fn u16_at(bytes: &[u8], at: usize) -> Result<u16, PackageError> {
    Ok(u16::from_le_bytes(array(bytes, at)?))
}

pub(crate) fn u32_at(bytes: &[u8], at: usize) -> Result<u32, PackageError> {
    Ok(u32::from_le_bytes(array(bytes, at)?))
}

pub(crate) fn u64_at(bytes: &[u8], at: usize) -> Result<u64, PackageError> {
    Ok(u64::from_le_bytes(array(bytes, at)?))
}
