//! In-memory host for the shared scenarios (contracts/host-io.md §6, FR-050). It executes each
//! effect synchronously, answers with the `io.*` result a real host would send, and records every
//! effect it saw. Limits come from the effect, as they do for the real hosts.

use proto123_engine::{Command, Effect, IoError, Session, UtcMillis};
use std::collections::{BTreeMap, VecDeque};

/// What a fake URL answers with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Response {
    Body(Vec<u8>),
    Status(u16),
}

pub struct FakeHost {
    /// Files readable by path.
    pub files: BTreeMap<String, Vec<u8>>,
    /// URLs fetchable by exact text. An unknown URL fails as an unreachable host does.
    pub urls: BTreeMap<String, Response>,
    /// Answers to picker opens, in order. `None` cancels the picker, and an empty queue does too.
    pub picks: VecDeque<Option<(String, Vec<u8>)>>,
    pub clock: UtcMillis,
    /// Every effect executed, in execution order.
    pub recorded: Vec<Effect>,
    /// When set, every write fails with `io` (a full disk or a read-only folder, say).
    pub fail_writes: bool,
    /// When set, fetches are recorded but never answered, so a load stays pending (busy and
    /// cancel scenarios).
    pub hold_fetches: bool,
    /// Every push that succeeded, as `(file name, bytes)`, in order.
    pub pushes: Vec<(String, Vec<u8>)>,
    /// When set, every push fails with this message (a server that refuses the request).
    pub push_failure: Option<String>,
}

impl FakeHost {
    pub fn new(clock: UtcMillis) -> Self {
        Self {
            files: BTreeMap::new(),
            urls: BTreeMap::new(),
            picks: VecDeque::new(),
            clock,
            recorded: Vec::new(),
            fail_writes: false,
            hold_fetches: false,
            pushes: Vec::new(),
            push_failure: None,
        }
    }

    /// Drains the session's queue and answers each effect, until the session queues nothing more.
    pub fn run(&mut self, session: &mut Session) {
        loop {
            let effects = session.take_effects(self.clock);
            if effects.is_empty() {
                return;
            }
            for effect in effects {
                let result = self.execute(&effect);
                self.recorded.push(effect);
                if let Some(command) = result {
                    session.dispatch(command);
                }
            }
        }
    }

    fn execute(&mut self, effect: &Effect) -> Option<Command> {
        match effect {
            Effect::PickFile {
                token, max_bytes, ..
            } => match self.picks.pop_front().flatten() {
                Some((name, bytes)) => Some(loaded(*token, name, bytes, None, *max_bytes)),
                None => Some(Command::IoPickerCancelled { token: *token }),
            },
            Effect::ReadFile {
                token,
                path,
                max_bytes,
            } => Some(match self.files.get(path) {
                Some(bytes) => loaded(
                    *token,
                    base_name(path).to_owned(),
                    bytes.clone(),
                    Some(path.clone()),
                    *max_bytes,
                ),
                None => failed(*token, IoError::NotFound),
            }),
            Effect::Fetch { .. } if self.hold_fetches => None,
            Effect::Fetch {
                token,
                url,
                max_bytes,
                ..
            } => Some(match self.urls.get(url) {
                Some(Response::Body(bytes)) => loaded(
                    *token,
                    last_segment(url).to_owned(),
                    bytes.clone(),
                    None,
                    *max_bytes,
                ),
                Some(Response::Status(status)) => failed(*token, IoError::Http { status: *status }),
                None => failed(*token, IoError::Network),
            }),
            Effect::WriteFile {
                token,
                path,
                bytes,
                overwrite,
                source,
            } => {
                if self.fail_writes {
                    return Some(failed(*token, IoError::Io));
                }
                let target_is_source = source.as_deref() == Some(path.as_str());
                if self.files.contains_key(path) && !overwrite && !target_is_source {
                    return Some(failed(*token, IoError::Exists));
                }
                self.files.insert(path.clone(), bytes.clone());
                Some(Command::IoWritten {
                    token: *token,
                    resolved_path: path.clone(),
                })
            }
            Effect::Push { token, name, bytes } => Some(match &self.push_failure {
                Some(message) => Command::IoPushed {
                    token: *token,
                    result: Err(message.clone()),
                },
                None => {
                    self.pushes.push((name.clone(), bytes.clone()));
                    Command::IoPushed {
                        token: *token,
                        result: Ok(()),
                    }
                }
            }),
            // A download is what the browser keeps; the picker can choose it later, so the fake
            // offers it to the next pick.
            Effect::Download { name, bytes, .. } => {
                self.picks.push_back(Some((name.clone(), bytes.clone())));
                None
            }
            // The fake answers fetches at once, so there is never one to cancel.
            // Quit leaves the host's loop; the fake has no loop to leave.
            Effect::CancelFetch { .. } | Effect::UnsavedChanged(_) | Effect::Quit => None,
        }
    }
}

/// A successful read, or `too_large` when the bytes exceed the limit the core gave.
fn loaded(token: u64, name: String, bytes: Vec<u8>, resolved: Option<String>, max: u64) -> Command {
    if u64::try_from(bytes.len()).is_ok_and(|len| len <= max) {
        Command::IoLoaded {
            token,
            name,
            bytes,
            resolved,
        }
    } else {
        failed(token, IoError::TooLarge)
    }
}

fn failed(token: u64, error: IoError) -> Command {
    Command::IoFailed { token, error }
}

fn base_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or_default()
}

/// The last path segment of a URL, without its query or fragment.
fn last_segment(url: &str) -> &str {
    let path = url.split(['?', '#']).next().unwrap_or_default();
    base_name(path)
}
