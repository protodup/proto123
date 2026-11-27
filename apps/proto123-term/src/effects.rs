//! Runs the core's effects on the native host (contracts/host-io.md §2, native column). Each
//! effect either needs nothing from the host or produces the `io.*` result the core waits for.

use proto123_engine::{Command, Effect, IoError};

/// Executes one effect and returns the result command the core is waiting for, if any.
pub fn run(effect: Effect) -> Option<Command> {
    match effect {
        // The app's own confirmation covers unsaved changes on native (FR-051, FR-061).
        Effect::UnsavedChanged(_) | Effect::CancelFetch { .. } => None,
        // These kinds are queued only by stories whose native I/O is not built yet. Answering
        // with a failure clears the pending operation and shows the error, so nothing is faked.
        Effect::PickFile { token, .. }
        | Effect::ReadFile { token, .. }
        | Effect::WriteFile { token, .. }
        | Effect::Fetch { token, .. } => Some(Command::IoFailed {
            token,
            error: IoError::Io,
        }),
        // The core queues a download only for the web host, so the terminal never receives one.
        Effect::Download { .. } => None,
    }
}
