//! Runs the core's effects on the native host (contracts/host-io.md §2, native column). Local
//! reads and writes finish at once and return their `io.*` result. A fetch runs on a worker
//! thread; its result comes back through `Runner::try_results` (research R23).

use crate::fs;
use crate::http::{self, Done};
use proto123_engine::{Command, Effect, IoError};
use std::collections::BTreeSet;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

/// What the loop must do after one effect.
#[derive(Debug, PartialEq)]
pub enum Step {
    Nothing,
    /// Dispatch this `io.*` result.
    Result(Command),
    /// Leave the loop and restore the terminal.
    Quit,
}

/// Owns the worker channel and the fetches the core still waits for. A token leaves `active` when
/// it is cancelled, so its late result is dropped (contracts/host-io.md §2, `CancelFetch`).
pub struct Runner {
    done_tx: Sender<Done>,
    done_rx: Receiver<Done>,
    active: BTreeSet<u64>,
    timeout: Duration,
}

impl Default for Runner {
    fn default() -> Self {
        Self::with_timeout(http::TIMEOUT)
    }
}

impl Runner {
    /// A runner whose fetches give up after `timeout` (the 30-second limit by default).
    pub fn with_timeout(timeout: Duration) -> Self {
        let (done_tx, done_rx) = mpsc::channel();
        Self {
            done_tx,
            done_rx,
            active: BTreeSet::new(),
            timeout,
        }
    }

    /// Fetches still running and not cancelled. The loop polls while this is non-zero.
    pub fn in_flight(&self) -> usize {
        self.active.len()
    }

    /// Runs one effect and says what the loop must do next.
    pub fn run(&mut self, effect: Effect) -> Step {
        match effect {
            // The app's own confirmation covers unsaved changes on native (FR-051, FR-061).
            Effect::UnsavedChanged(_) => Step::Nothing,
            Effect::CancelFetch { token } => {
                self.active.remove(&token);
                Step::Nothing
            }
            Effect::Quit => Step::Quit,
            Effect::Fetch {
                token,
                url,
                max_bytes,
                ..
            } => {
                self.active.insert(token);
                http::spawn(token, url, max_bytes, self.timeout, self.done_tx.clone());
                Step::Nothing
            }
            Effect::ReadFile {
                token,
                path,
                max_bytes,
            } => Step::Result(match fs::read_file(&path, max_bytes) {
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
            } => Step::Result(
                match fs::write_file(&path, &bytes, overwrite, source.as_deref()) {
                    Ok(resolved_path) => Command::IoWritten {
                        token,
                        resolved_path,
                    },
                    Err(error) => Command::IoFailed { token, error },
                },
            ),
            // The picker is web-only, so the core never asks native for one. Answering with a
            // failure clears the pending operation and shows the error.
            Effect::PickFile { token, .. } => Step::Result(Command::IoFailed {
                token,
                error: IoError::Io,
            }),
            // The core queues a download only for the web host, so the terminal never receives one.
            Effect::Download { .. } => Step::Nothing,
        }
    }

    /// The results of fetches that finished since the last call, without waiting. A result whose
    /// fetch was cancelled is dropped.
    pub fn try_results(&mut self) -> Vec<Command> {
        let mut out = Vec::new();
        while let Ok(done) = self.done_rx.try_recv() {
            if self.active.remove(&done.token) {
                out.push(result_command(done));
            }
        }
        out
    }
}

/// The `io.*` command for a finished fetch. The name is the URL's last path segment, as the host
/// reports it (contracts/host-io.md §3); the core decodes it.
pub fn result_command(done: Done) -> Command {
    let name = done
        .url
        .split(['?', '#'])
        .next()
        .and_then(|path| path.rsplit('/').next())
        .unwrap_or_default()
        .to_owned();
    match done.result {
        Ok(bytes) => Command::IoLoaded {
            token: done.token,
            name,
            bytes,
            resolved: None,
        },
        Err(error) => Command::IoFailed {
            token: done.token,
            error,
        },
    }
}
