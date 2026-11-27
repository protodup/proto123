//! Native file adapter (contracts/native-cli.md "File system rules"; FR-021, FR-035). Reads and
//! writes local files for the core's `ReadFile` and `WriteFile` effects. Failures are mapped to
//! typed `IoError` codes only, so no OS message reaches the status bar (FR-040).

use proto123_engine::IoError;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

/// A file read from disk, with the absolute path the core keeps as the document source.
pub struct Loaded {
    pub name: String,
    pub bytes: Vec<u8>,
    pub resolved: String,
}

/// Reads `path` (relative to the working directory) if it is a regular file of at most
/// `max_bytes` bytes.
pub fn read_file(path: &str, max_bytes: u64) -> Result<Loaded, IoError> {
    let resolved = absolute(path)?;
    let metadata = fs::metadata(&resolved).map_err(map_error)?;
    if metadata.is_dir() {
        return Err(IoError::InvalidPath);
    }
    if metadata.len() > max_bytes {
        return Err(IoError::TooLarge);
    }
    let mut bytes = Vec::new();
    File::open(&resolved)
        .map_err(map_error)?
        .take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(map_error)?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > max_bytes {
        return Err(IoError::TooLarge);
    }
    let name = resolved
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(Loaded {
        name,
        bytes,
        resolved: resolved.to_string_lossy().into_owned(),
    })
}

/// Writes `bytes` to `path`. The bytes go to a temporary file in the target's directory, which is
/// synced and renamed over the target, so a failed write leaves the target as it was. Returns the
/// absolute path written.
///
/// An existing target is refused unless `overwrite` is set or it is the file the document came
/// from (`source`).
pub fn write_file(
    path: &str,
    bytes: &[u8],
    overwrite: bool,
    source: Option<&str>,
) -> Result<String, IoError> {
    let target = absolute(path)?;
    if target.is_dir() {
        return Err(IoError::InvalidPath);
    }
    let from_source = source.is_some_and(|s| Path::new(s) == target);
    if target.exists() && !overwrite && !from_source {
        return Err(IoError::Exists);
    }
    let directory = target.parent().ok_or(IoError::InvalidPath)?;
    let file_name = target.file_name().ok_or(IoError::InvalidPath)?;
    let mut temp_name = file_name.to_os_string();
    temp_name.push(format!(".proto123-tmp-{}", std::process::id()));
    let temp = directory.join(temp_name);

    let written = write_temp(&temp, bytes).and_then(|()| fs::rename(&temp, &target));
    if let Err(error) = written {
        // The temporary file is never left behind; the target was not touched.
        let _ = fs::remove_file(&temp);
        return Err(map_error(error));
    }
    Ok(target.to_string_lossy().into_owned())
}

fn write_temp(temp: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(temp)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// The absolute form of `path`, resolved against the working directory.
fn absolute(path: &str) -> Result<PathBuf, IoError> {
    if path.is_empty() {
        return Err(IoError::InvalidPath);
    }
    std::path::absolute(path).map_err(map_error)
}

/// Maps an OS error to the typed code the core shows (contracts/host-io.md §4).
fn map_error(error: io::Error) -> IoError {
    use io::ErrorKind;
    match error.kind() {
        ErrorKind::NotFound => IoError::NotFound,
        ErrorKind::PermissionDenied => IoError::Permission,
        ErrorKind::AlreadyExists => IoError::Exists,
        ErrorKind::StorageFull => IoError::NoSpace,
        ErrorKind::IsADirectory | ErrorKind::InvalidInput | ErrorKind::InvalidFilename => {
            IoError::InvalidPath
        }
        ErrorKind::TimedOut => IoError::Timeout,
        _ => IoError::Io,
    }
}
