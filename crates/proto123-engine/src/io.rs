//! Host I/O protocol (contracts/host-io.md, research R7). Commands queue `Intent`s; the host
//! drains them as `Effect`s through `Session::take_effects`. Results return as `io.*` commands
//! carrying the token of the effect they answer. A result whose token is not the pending one
//! changes nothing.

use crate::files::{self, ODS_MIME};
use crate::session::{Session, Status, StatusArgs, StatusKind};
use crate::strings::StringKey;

/// Largest token issued. Tokens stay exact as JavaScript numbers (contract §3).
pub const MAX_TOKEN: u64 = (1 << 53) - 1;

/// Input size limit the host enforces for reads (FR-030, FR-035).
pub const MAX_INPUT_BYTES: u64 = 64 * 1024 * 1024;

/// File types the web picker offers (contract §2).
pub const PICKER_ACCEPT: &str = ".ods,.xlsx,.csv,.tsv,.tab";

/// Milliseconds since the Unix epoch, UTC, from the host clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UtcMillis(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FetchMode {
    SameOrigin,
    Cors,
}

/// Failure codes hosts send (contract §4). Hosts never send raw OS or library messages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IoError {
    NotFound,
    Permission,
    Exists,
    InvalidPath,
    NoSpace,
    Io,
    Network,
    Timeout,
    Http { status: u16 },
    TooLarge,
    Cancelled,
}

impl IoError {
    /// The typed code shown in the status bar (FR-040).
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotFound => "not_found",
            Self::Permission => "permission",
            Self::Exists => "exists",
            Self::InvalidPath => "invalid_path",
            Self::NoSpace => "no_space",
            Self::Io => "io",
            Self::Network => "network",
            Self::Timeout => "timeout",
            Self::Http { .. } => "http",
            Self::TooLarge => "too_large",
            Self::Cancelled => "cancelled",
        }
    }

    /// The catalog message for this failure (FR-040). Each code has its own reason.
    pub fn status_key(&self) -> StringKey {
        match self {
            Self::NotFound => StringKey::StatusIoNotFound,
            Self::Permission => StringKey::StatusIoPermission,
            Self::Exists => StringKey::StatusIoExists,
            Self::InvalidPath => StringKey::StatusIoInvalidPath,
            Self::NoSpace => StringKey::StatusIoNoSpace,
            Self::Io => StringKey::StatusIoIo,
            Self::Network => StringKey::StatusIoNetwork,
            Self::Timeout => StringKey::StatusIoTimeout,
            Self::Http { .. } => StringKey::StatusIoHttp,
            Self::TooLarge => StringKey::StatusIoTooLarge,
            Self::Cancelled => StringKey::StatusIoCancelled,
        }
    }

    fn status_args(&self) -> StatusArgs {
        StatusArgs {
            code: Some(self.code()),
            count: match self {
                Self::Http { status } => Some(usize::from(*status)),
                _ => None,
            },
            ..StatusArgs::default()
        }
    }
}

/// What the host knows when it starts (data-model "HostKind, StartupConfig", contracts/host-io.md §5).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StartupConfig {
    /// The web page's address. `?file=` and relative addresses resolve against it (web only).
    pub page_url: Option<String>,
    /// The default file the host page names, used when the page URL has no `?file=` (web only).
    pub initial_file: Option<String>,
    /// Whether the page allows files from other origins (FR-036, web only).
    pub allow_cross_origin: bool,
    /// Whether a Push Server destination is configured (FR-038).
    pub push_configured: bool,
    /// The native command-line argument: a path, or an `http(s)` address (FR-037, native only).
    pub startup_source: Option<String>,
}

/// What the core still waits for. At most one exists at a time (FR-039).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PendingKind {
    /// `url` is the address being fetched, without its fragment (R9).
    Fetch {
        cancellable: bool,
        url: String,
    },
    ReadFile,
    /// `revision` is the document revision the bytes were built from (FR-015).
    WriteFile {
        path: String,
        overwrite: bool,
        revision: u64,
    },
    /// `name` is the file name sent; `revision` is the revision the bytes were captured at.
    Push {
        name: String,
        revision: u64,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    pub token: u64,
    pub kind: PendingKind,
}

/// Returned when an I/O operation is requested while another is pending.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IoBusy;

/// What a command asks the host to do. Tokens are already assigned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Intent {
    PickFile {
        token: u64,
    },
    ReadFile {
        token: u64,
        path: String,
    },
    Fetch {
        token: u64,
        url: String,
        mode: FetchMode,
    },
    CancelFetch {
        token: u64,
    },
    /// Leave the host's loop. Native only; the web host never receives it.
    Quit,
    /// Built into bytes when the queue drains, so the bytes match the document at that moment.
    WriteFile {
        token: u64,
        path: String,
        overwrite: bool,
        source: Option<String>,
    },
    /// A web save: the bytes are handed to the browser as a download (FR-015).
    Download {
        name: String,
    },
    /// Built into bytes when the queue drains, like `WriteFile`.
    Push {
        token: u64,
        name: String,
    },
    UnsavedChanged(bool),
}

/// What the host executes, in queue order. Limits come from the core, never the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    PickFile {
        token: u64,
        accept: &'static str,
        max_bytes: u64,
    },
    ReadFile {
        token: u64,
        path: String,
        max_bytes: u64,
    },
    Fetch {
        token: u64,
        url: String,
        mode: FetchMode,
        max_bytes: u64,
    },
    CancelFetch {
        token: u64,
    },
    /// Leave the host's loop (native `app.quit`).
    Quit,
    /// A write's bytes: the whole `.ods` package of the current workbook at `now`.
    WriteFile {
        token: u64,
        path: String,
        bytes: Vec<u8>,
        overwrite: bool,
        source: Option<String>,
    },
    Download {
        name: String,
        bytes: Vec<u8>,
        mime: String,
    },
    /// The whole `.ods` package at `now`, sent to the configured destination (FR-038).
    Push {
        token: u64,
        name: String,
        bytes: Vec<u8>,
    },
    UnsavedChanged(bool),
}

impl Session {
    /// Drains the queued intents as effects, in queue order. Byte-bearing effects are built now,
    /// stamped with `now` (contracts/host-io.md §1).
    pub fn take_effects(&mut self, now: UtcMillis) -> Vec<Effect> {
        let intents = std::mem::take(&mut self.intents);
        intents
            .into_iter()
            .map(|intent| self.effect_of(intent, now))
            .collect()
    }

    fn effect_of(&self, intent: Intent, now: UtcMillis) -> Effect {
        match intent {
            Intent::PickFile { token } => Effect::PickFile {
                token,
                accept: PICKER_ACCEPT,
                max_bytes: MAX_INPUT_BYTES,
            },
            Intent::ReadFile { token, path } => Effect::ReadFile {
                token,
                path,
                max_bytes: MAX_INPUT_BYTES,
            },
            Intent::Fetch { token, url, mode } => Effect::Fetch {
                token,
                url,
                mode,
                max_bytes: MAX_INPUT_BYTES,
            },
            Intent::CancelFetch { token } => Effect::CancelFetch { token },
            Intent::Quit => Effect::Quit,
            Intent::WriteFile {
                token,
                path,
                overwrite,
                source,
            } => Effect::WriteFile {
                token,
                path,
                bytes: files::encode(self.calc().workbook(), now),
                overwrite,
                source,
            },
            Intent::Download { name } => Effect::Download {
                name,
                bytes: files::encode(self.calc().workbook(), now),
                mime: ODS_MIME.to_owned(),
            },
            Intent::Push { token, name } => Effect::Push {
                token,
                name,
                bytes: files::encode(self.calc().workbook(), now),
            },
            Intent::UnsavedChanged(unsaved) => Effect::UnsavedChanged(unsaved),
        }
    }

    /// Queues an intent for the host.
    pub fn queue(&mut self, intent: Intent) {
        self.intents.push(intent);
    }

    /// The operation the core is waiting for, if any.
    pub fn pending(&self) -> Option<&Pending> {
        self.pending.as_ref()
    }

    /// Marks an operation pending and returns its token. Refused while another is pending.
    pub fn start_pending(&mut self, kind: PendingKind) -> Result<u64, IoBusy> {
        if self.pending.is_some() {
            return Err(IoBusy);
        }
        let token = self.issue_token();
        self.pending = Some(Pending { token, kind });
        Ok(token)
    }

    /// Issues the token of a picker opening. Picker opens are not pending (research R24); only the
    /// last one is accepted.
    pub fn start_pick(&mut self) -> u64 {
        let token = self.issue_token();
        self.last_pick_token = Some(token);
        token
    }

    fn issue_token(&mut self) -> u64 {
        self.next_token = if self.next_token >= MAX_TOKEN {
            1
        } else {
            self.next_token + 1
        };
        self.next_token
    }

    /// Clears the pending operation if `token` is its token.
    pub(crate) fn take_pending(&mut self, token: u64) -> bool {
        if self.pending.as_ref().is_some_and(|p| p.token == token) {
            self.pending = None;
            true
        } else {
            false
        }
    }

    /// A successful result. Applying it belongs to the story that queued the operation; until one
    /// does, the pending operation is only cleared.
    pub(crate) fn io_succeeded(&mut self, token: u64) {
        self.take_pending(token);
    }

    pub(crate) fn io_failed(&mut self, token: u64, error: IoError) {
        if error == IoError::Exists
            && let Some(path) = self.take_write_target(token)
        {
            // The target exists and the write did not allow overwriting: ask first (FR-017).
            self.ask_overwrite(path);
            return;
        }
        if !self.take_pending(token) || error == IoError::Cancelled {
            return;
        }
        self.set_status(Status {
            key: error.status_key(),
            args: error.status_args(),
            hint: None,
            kind: StatusKind::Error,
        });
    }

    /// A push result (FR-015, FR-045). `Ok` clears the unsaved flag only when nothing changed
    /// after the bytes were captured. `Err` shows the host's message, cut and cleaned (R25).
    pub(crate) fn io_pushed(&mut self, token: u64, result: Result<(), String>) {
        let (name, captured) = match self.pending() {
            Some(Pending {
                token: pending,
                kind: PendingKind::Push { name, revision },
            }) if *pending == token => (name.clone(), *revision),
            _ => return,
        };
        self.take_pending(token);
        match result {
            Ok(()) => {
                let unsaved = self.document().revision != captured;
                self.set_unsaved(unsaved);
                self.set_status(Status {
                    key: StringKey::StatusPushed,
                    args: StatusArgs {
                        name: Some(name),
                        ..StatusArgs::default()
                    },
                    hint: None,
                    kind: StatusKind::Info,
                });
            }
            Err(message) => self.set_status(Status {
                key: StringKey::StatusPushFailed,
                args: StatusArgs::with_detail(&message),
                hint: None,
                kind: StatusKind::Error,
            }),
        }
    }

    pub(crate) fn picker_cancelled(&mut self, token: u64) {
        if self.last_pick_token == Some(token) {
            self.last_pick_token = None;
        }
    }

    /// `Esc` while a cancellable fetch is pending: cancel it and ignore its late result.
    pub(crate) fn io_cancel(&mut self) {
        let Some(Pending {
            token,
            kind: PendingKind::Fetch {
                cancellable: true, ..
            },
        }) = self.pending.clone()
        else {
            return;
        };
        self.pending = None;
        self.queue(Intent::CancelFetch { token });
        self.set_status(Status {
            key: StringKey::StatusLoadCancelled,
            args: StatusArgs::default(),
            hint: None,
            kind: StatusKind::Info,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::HostKind;

    /// Reaching 2^53 by issuing tokens is not practical, so the wrap is checked on the counter.
    #[test]
    fn tokens_wrap_before_they_leave_the_exact_integer_range() {
        let mut s = Session::new(proto123_theme::high_contrast(), HostKind::Native);
        s.next_token = MAX_TOKEN - 1;
        assert_eq!(s.start_pick(), MAX_TOKEN);
        assert_eq!(s.start_pick(), 1);
    }
}
