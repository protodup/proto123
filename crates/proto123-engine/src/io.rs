//! Host I/O protocol (contracts/host-io.md, research R7). Commands queue `Intent`s; the host
//! drains them as `Effect`s through `Session::take_effects`. Results return as `io.*` commands
//! carrying the token of the effect they answer. A result whose token is not the pending one
//! changes nothing.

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

/// What the core still waits for. At most one exists at a time (FR-039).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PendingKind {
    Fetch { cancellable: bool },
    ReadFile,
    WriteFile { path: String, overwrite: bool },
    Push,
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
    UnsavedChanged(bool),
}

impl Effect {
    fn from_intent(intent: Intent) -> Self {
        match intent {
            Intent::PickFile { token } => Self::PickFile {
                token,
                accept: PICKER_ACCEPT,
                max_bytes: MAX_INPUT_BYTES,
            },
            Intent::ReadFile { token, path } => Self::ReadFile {
                token,
                path,
                max_bytes: MAX_INPUT_BYTES,
            },
            Intent::Fetch { token, url, mode } => Self::Fetch {
                token,
                url,
                mode,
                max_bytes: MAX_INPUT_BYTES,
            },
            Intent::CancelFetch { token } => Self::CancelFetch { token },
            Intent::UnsavedChanged(unsaved) => Self::UnsavedChanged(unsaved),
        }
    }
}

impl Session {
    /// Drains the queued intents as effects, in queue order. Byte-bearing effects (write,
    /// download, push) will be built from the document at `now`; none is queued yet.
    pub fn take_effects(&mut self, _now: UtcMillis) -> Vec<Effect> {
        std::mem::take(&mut self.intents)
            .into_iter()
            .map(Effect::from_intent)
            .collect()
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
    fn take_pending(&mut self, token: u64) -> bool {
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
        if !self.take_pending(token) || error == IoError::Cancelled {
            return;
        }
        self.set_status(Status {
            key: StringKey::StatusIoFailed,
            args: error.status_args(),
            hint: None,
            kind: StatusKind::Error,
        });
    }

    /// A push result. `Err` shows the host's message, cut and cleaned (R25).
    pub(crate) fn io_pushed(&mut self, token: u64, result: Result<(), String>) {
        match result {
            Ok(()) => self.io_succeeded(token),
            Err(message) => {
                if self.take_pending(token) {
                    self.set_status(Status {
                        key: StringKey::StatusPushFailed,
                        args: StatusArgs::with_detail(&message),
                        hint: None,
                        kind: StatusKind::Error,
                    });
                }
            }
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
            kind: PendingKind::Fetch { cancellable: true },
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
