//! Runs the core's effects on the native host (contracts/host-io.md §2, native column). Each
//! effect either needs nothing from the host or produces the `io.*` result the core waits for.

use crate::fs;
use proto123_engine::{Command, Effect, IoError};

/// Executes one effect and returns the result command the core is waiting for, if any.
pub fn run(effect: Effect) -> Option<Command> {
    match effect {
        // The app's own confirmation covers unsaved changes on native (FR-051, FR-061).
        Effect::UnsavedChanged(_) | Effect::CancelFetch { .. } => None,
        Effect::ReadFile {
            token,
            path,
            max_bytes,
        } => Some(match fs::read_file(&path, max_bytes) {
            Ok(file) => Command::IoLoaded {
                token,
                name: file.name,
                bytes: file.bytes,
                resolved: Some(file.resolved),
            },
            Err(error) => Command::IoFailed { token, error },
        }),
        Effect::WriteFile {
            token,
            path,
            bytes,
            overwrite,
            source,
        } => Some(
            match fs::write_file(&path, &bytes, overwrite, source.as_deref()) {
                Ok(resolved_path) => Command::IoWritten {
                    token,
                    resolved_path,
                },
                Err(error) => Command::IoFailed { token, error },
            },
        ),
        // These kinds are not built on native yet (the picker is web-only; fetch is US4).
        // Answering with a failure clears the pending operation and shows the error.
        Effect::PickFile { token, .. } | Effect::Fetch { token, .. } => Some(Command::IoFailed {
            token,
            error: IoError::Io,
        }),
        // The core queues a download only for the web host, so the terminal never receives one.
        Effect::Download { .. } => None,
    }
}
