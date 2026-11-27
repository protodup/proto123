//! Dialog prompts (`DIALOG` mode): confirmations, single-line text prompts, and the Copy/Move
//! range prompts (Spec 002 data-model "Prompt").

use crate::command::{CaretKey, PromptButton};
use crate::session::{Mode, Session, Status, StatusArgs, StatusKind};
use crate::strings::StringKey;
use proto123_coord::{CellAddr, CellRange, MAX_COL, MAX_ROW, RefAddr, SheetId};
use proto123_ops::Op;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RangePromptKind {
    Copy,
    Move,
}

/// What a confirmed prompt does next (the spec's `Then`; renamed here so it does not share a
/// name with the commit-and-move `command::Then`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Continuation {
    New,
    Open,
    LoadUrl,
}

/// The question a confirmation asks (FR-015, FR-017, FR-061).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfirmKind {
    Discard(Continuation),
    Overwrite { path: String },
    Quit,
}

/// The field a text prompt edits. The action each kind triggers is built with its story.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextKind {
    SavePath,
    OpenPath,
    Url,
    SheetName(SheetId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Prompt {
    /// A yes/no question. `focus` defaults to No, so Enter alone never confirms.
    Confirm {
        kind: ConfirmKind,
        focus: PromptButton,
    },
    /// A single-line field with `[OK]` and `[Cancel]`.
    Text {
        kind: TextKind,
        text: String,
        caret: usize,
        focus: Option<PromptButton>,
    },
    RangeSource {
        kind: RangePromptKind,
        text: String,
        caret: usize,
        pristine: bool,
        anchor: Option<CellAddr>,
        cursor: Option<CellAddr>,
        focus: Option<PromptButton>,
    },
    RangeDest {
        kind: RangePromptKind,
        src: CellRange,
        text: String,
        caret: usize,
        pristine: bool,
        anchor: Option<CellAddr>,
        cursor: Option<CellAddr>,
        focus: Option<PromptButton>,
    },
}

impl Prompt {
    pub fn label_key(&self) -> StringKey {
        match self {
            Self::Confirm { kind, .. } => match kind {
                ConfirmKind::Discard(Continuation::New) => StringKey::PromptConfirmNew,
                ConfirmKind::Discard(Continuation::Open) => StringKey::PromptDiscardOpen,
                ConfirmKind::Discard(Continuation::LoadUrl) => StringKey::PromptDiscardLoadUrl,
                ConfirmKind::Overwrite { .. } => StringKey::PromptOverwrite,
                ConfirmKind::Quit => StringKey::PromptConfirmQuit,
            },
            Self::Text { kind, .. } => match kind {
                TextKind::SavePath => StringKey::PromptTextSavePath,
                TextKind::OpenPath => StringKey::PromptTextOpenPath,
                TextKind::Url => StringKey::PromptTextUrl,
                TextKind::SheetName(_) => StringKey::PromptTextSheetName,
            },
            Self::RangeSource {
                kind: RangePromptKind::Copy,
                ..
            } => StringKey::PromptCopySource,
            Self::RangeDest {
                kind: RangePromptKind::Copy,
                ..
            } => StringKey::PromptCopyDest,
            Self::RangeSource {
                kind: RangePromptKind::Move,
                ..
            } => StringKey::PromptMoveSource,
            Self::RangeDest {
                kind: RangePromptKind::Move,
                ..
            } => StringKey::PromptMoveDest,
        }
    }

    /// The editable text, empty for confirmations.
    pub fn text(&self) -> &str {
        match self {
            Self::Confirm { .. } => "",
            Self::Text { text, .. }
            | Self::RangeSource { text, .. }
            | Self::RangeDest { text, .. } => text,
        }
    }

    pub fn caret(&self) -> usize {
        match self {
            Self::Confirm { .. } => 0,
            Self::Text { caret, .. }
            | Self::RangeSource { caret, .. }
            | Self::RangeDest { caret, .. } => *caret,
        }
    }

    pub fn is_pristine(&self) -> bool {
        match self {
            Self::RangeSource { pristine, .. } | Self::RangeDest { pristine, .. } => *pristine,
            _ => false,
        }
    }

    pub fn is_pointing(&self) -> bool {
        self.pointing_cursor().is_some()
    }

    pub fn pointing_cursor(&self) -> Option<CellAddr> {
        match self {
            Self::RangeSource { cursor, .. } | Self::RangeDest { cursor, .. } => *cursor,
            _ => None,
        }
    }

    pub fn pointing_anchor(&self) -> Option<CellAddr> {
        match self {
            Self::RangeSource { anchor, .. } | Self::RangeDest { anchor, .. } => *anchor,
            _ => None,
        }
    }

    /// True for the Copy/Move range prompts, the only prompts that accept pointing.
    pub fn accepts_pointing(&self) -> bool {
        matches!(self, Self::RangeSource { .. } | Self::RangeDest { .. })
    }

    pub fn focus(&self) -> Option<PromptButton> {
        match self {
            Self::Confirm { focus, .. } => Some(*focus),
            Self::Text { focus, .. }
            | Self::RangeSource { focus, .. }
            | Self::RangeDest { focus, .. } => *focus,
        }
    }
}

fn byte_index(s: &str, char_idx: usize) -> usize {
    s.char_indices().nth(char_idx).map_or(s.len(), |(i, _)| i)
}

fn char_len(s: &str) -> usize {
    s.chars().count()
}

fn format_range_or_cell(range: CellRange) -> String {
    if range.start() == range.end() {
        range.start().to_string()
    } else {
        range.to_string()
    }
}

fn parse_range_or_cell(text: &str) -> Option<CellRange> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(r) = CellRange::parse(trimmed) {
        return Some(r);
    }
    RefAddr::parse(trimmed).map(|r| CellRange::new(r.addr, r.addr))
}

impl Session {
    pub(crate) fn file_new_workbook(&mut self) -> bool {
        if self.pending().is_some() {
            self.set_status(Status {
                key: StringKey::StatusIoBusy,
                args: StatusArgs::default(),
                hint: None,
                kind: StatusKind::Error,
            });
            return false;
        }
        if !self.document().unsaved {
            self.reset_workbook();
            return false;
        }
        self.set_prompt(Some(Prompt::Confirm {
            kind: ConfirmKind::Discard(Continuation::New),
            focus: PromptButton::No,
        }));
        self.set_mode(Mode::Dialog);
        false
    }

    /// Opens a single-line text prompt with `initial` text and the caret at its end.
    pub(crate) fn open_text_prompt(&mut self, kind: TextKind, initial: String) {
        let caret = char_len(&initial);
        self.set_prompt(Some(Prompt::Text {
            kind,
            text: initial,
            caret,
            focus: None,
        }));
        self.set_mode(Mode::Dialog);
    }

    pub(crate) fn open_copy_prompt(&mut self) {
        self.open_range_prompt(RangePromptKind::Copy);
    }

    pub(crate) fn open_move_prompt(&mut self) {
        self.open_range_prompt(RangePromptKind::Move);
    }

    fn open_range_prompt(&mut self, kind: RangePromptKind) {
        let initial = format_range_or_cell(self.selection());
        let caret = char_len(&initial);
        self.set_prompt(Some(Prompt::RangeSource {
            kind,
            text: initial,
            caret,
            pristine: true,
            anchor: None,
            cursor: None,
            focus: None,
        }));
        self.set_mode(Mode::Dialog);
    }

    /// Reports an action that is declared but not built yet. The dialog closes; nothing changes.
    pub(crate) fn action_not_available(&mut self) -> bool {
        self.set_prompt(None);
        self.set_mode(Mode::Ready);
        self.set_status(Status {
            key: StringKey::StatusNotAvailable,
            args: StatusArgs::default(),
            hint: None,
            kind: StatusKind::Error,
        });
        false
    }

    /// Runs a confirmed question.
    fn confirmed(&mut self, kind: ConfirmKind) -> bool {
        match kind {
            ConfirmKind::Discard(Continuation::New) => {
                self.reset_workbook();
                true
            }
            ConfirmKind::Discard(Continuation::Open) => {
                self.start_open();
                false
            }
            ConfirmKind::Discard(Continuation::LoadUrl) => {
                self.start_load_url();
                false
            }
            ConfirmKind::Overwrite { path } => {
                self.overwrite_confirmed(path);
                false
            }
            ConfirmKind::Quit => {
                self.close_prompt();
                self.queue(crate::io::Intent::Quit);
                false
            }
        }
    }

    pub(crate) fn prompt_input(&mut self, c: char) -> bool {
        if self.mode() != Mode::Dialog {
            return false;
        }
        let Some(mut prompt) = self.prompt().cloned() else {
            return false;
        };
        match &mut prompt {
            Prompt::Confirm { kind, .. } => match c {
                'y' | 'Y' => {
                    let kind = kind.clone();
                    return self.confirmed(kind);
                }
                'n' | 'N' => {
                    self.prompt_cancel();
                    return false;
                }
                _ => return false,
            },
            Prompt::Text {
                text, caret, focus, ..
            } => {
                *focus = None;
                let at = byte_index(text, *caret);
                text.insert(at, c);
                *caret += 1;
            }
            Prompt::RangeSource {
                text,
                caret,
                pristine,
                anchor,
                cursor,
                focus,
                ..
            }
            | Prompt::RangeDest {
                text,
                caret,
                pristine,
                anchor,
                cursor,
                focus,
                ..
            } => {
                *anchor = None;
                *cursor = None;
                *focus = None;
                if *pristine {
                    *text = c.to_string();
                    *caret = 1;
                    *pristine = false;
                } else {
                    let at = byte_index(text, *caret);
                    text.insert(at, c);
                    *caret += 1;
                }
            }
        }
        self.set_prompt(Some(prompt));
        false
    }

    pub(crate) fn prompt_caret(&mut self, key: CaretKey) {
        if self.mode() != Mode::Dialog {
            return;
        }
        let Some(mut prompt) = self.prompt().cloned() else {
            return;
        };
        match &mut prompt {
            Prompt::Confirm { focus, .. } => {
                if matches!(key, CaretKey::Left | CaretKey::Right) {
                    *focus = match *focus {
                        PromptButton::Yes => PromptButton::No,
                        _ => PromptButton::Yes,
                    };
                }
            }
            Prompt::Text {
                text, caret, focus, ..
            } => {
                *focus = None;
                edit_caret(text, caret, key);
            }
            Prompt::RangeSource {
                text,
                caret,
                pristine,
                anchor,
                cursor,
                focus,
                ..
            }
            | Prompt::RangeDest {
                text,
                caret,
                pristine,
                anchor,
                cursor,
                focus,
                ..
            } => {
                *pristine = false;
                *anchor = None;
                *cursor = None;
                *focus = None;
                edit_caret(text, caret, key);
            }
        }
        self.set_prompt(Some(prompt));
    }

    /// Moves the caret of a text prompt to character `index`, clamped to the text end (a click
    /// in the field, FR-019). Other prompts ignore it.
    pub(crate) fn prompt_caret_at(&mut self, index: usize) {
        if self.mode() != Mode::Dialog {
            return;
        }
        let Some(mut prompt) = self.prompt().cloned() else {
            return;
        };
        let Prompt::Text {
            text, caret, focus, ..
        } = &mut prompt
        else {
            return;
        };
        *focus = None;
        *caret = index.min(char_len(text));
        self.set_prompt(Some(prompt));
    }

    pub(crate) fn point_in_prompt(&mut self, new_anchor: Option<CellAddr>, new_cursor: CellAddr) {
        if self.mode() != Mode::Dialog {
            return;
        }
        let Some(mut prompt) = self.prompt().cloned() else {
            return;
        };
        if !prompt.accepts_pointing() {
            return;
        }
        let formatted = match new_anchor {
            Some(a) if a != new_cursor => CellRange::new(a, new_cursor).to_string(),
            _ => new_cursor.to_string(),
        };
        let len = char_len(&formatted);
        match &mut prompt {
            Prompt::RangeSource {
                text,
                caret,
                pristine,
                anchor,
                cursor,
                focus,
                ..
            }
            | Prompt::RangeDest {
                text,
                caret,
                pristine,
                anchor,
                cursor,
                focus,
                ..
            } => {
                *text = formatted;
                *caret = len;
                *pristine = false;
                *anchor = new_anchor;
                *cursor = Some(new_cursor);
                *focus = None;
            }
            Prompt::Confirm { .. } | Prompt::Text { .. } => return,
        }
        self.set_prompt(Some(prompt));
        self.follow_addr(new_cursor);
    }

    pub(crate) fn prompt_focus(&mut self, button: PromptButton) {
        if self.mode() != Mode::Dialog {
            return;
        }
        let Some(mut prompt) = self.prompt().cloned() else {
            return;
        };
        match &mut prompt {
            Prompt::Confirm { focus, .. } => {
                if matches!(button, PromptButton::Yes | PromptButton::No) {
                    *focus = button;
                }
            }
            Prompt::Text { focus, .. } => {
                if matches!(button, PromptButton::Ok | PromptButton::Cancel) {
                    *focus = Some(button);
                }
            }
            Prompt::RangeSource { focus, .. } | Prompt::RangeDest { focus, .. } => {
                *focus = Some(button);
            }
        }
        self.set_prompt(Some(prompt));
    }

    pub(crate) fn prompt_submit(&mut self) -> bool {
        if self.mode() != Mode::Dialog {
            return false;
        }
        let Some(prompt) = self.prompt().cloned() else {
            return false;
        };
        if matches!(
            prompt.focus(),
            Some(PromptButton::Cancel | PromptButton::No)
        ) {
            self.prompt_cancel();
            return false;
        }
        match prompt {
            Prompt::Confirm { kind, focus } => {
                if focus == PromptButton::Yes {
                    self.confirmed(kind)
                } else {
                    self.prompt_cancel();
                    false
                }
            }
            Prompt::Text { kind, text, .. } => self.submit_text(kind, &text),
            Prompt::RangeSource { kind, text, .. } => {
                let Some(src) = parse_range_or_cell(&text) else {
                    self.set_status(Status {
                        key: StringKey::DiagInvalidRange,
                        args: StatusArgs::default(),
                        hint: None,
                        kind: StatusKind::Error,
                    });
                    return false;
                };
                let dest_default = self.active().to_string();
                let caret = char_len(&dest_default);
                self.set_prompt(Some(Prompt::RangeDest {
                    kind,
                    src,
                    text: dest_default,
                    caret,
                    pristine: true,
                    anchor: None,
                    cursor: None,
                    focus: None,
                }));
                false
            }
            Prompt::RangeDest {
                kind, src, text, ..
            } => {
                let Some(dest) = parse_range_or_cell(&text) else {
                    self.set_status(Status {
                        key: StringKey::DiagInvalidRange,
                        args: StatusArgs::default(),
                        hint: None,
                        kind: StatusKind::Error,
                    });
                    return false;
                };
                if kind == RangePromptKind::Move {
                    let end_c = dest
                        .start()
                        .col()
                        .saturating_add(src.width().saturating_sub(1));
                    let end_r = dest
                        .start()
                        .row()
                        .saturating_add(src.height().saturating_sub(1));
                    if end_c > MAX_COL || end_r > MAX_ROW {
                        self.set_status(Status {
                            key: StringKey::DiagMoveOutOfGrid,
                            args: StatusArgs::default(),
                            hint: None,
                            kind: StatusKind::Error,
                        });
                        return false;
                    }
                }
                self.set_prompt(None);
                self.set_mode(Mode::Ready);
                let op = match kind {
                    RangePromptKind::Copy => Op::Copy { src, dest },
                    RangePromptKind::Move => Op::Move { src, dest },
                };
                self.apply_op(op)
            }
        }
    }

    pub(crate) fn prompt_cancel(&mut self) {
        if self.mode() != Mode::Dialog {
            return;
        }
        self.set_prompt(None);
        self.set_mode(Mode::Ready);
    }
}

/// Moves the caret or deletes a character, for a text field.
fn edit_caret(text: &mut String, caret: &mut usize, key: CaretKey) {
    let len = char_len(text);
    match key {
        CaretKey::Left => *caret = caret.saturating_sub(1),
        CaretKey::Right => *caret = (*caret + 1).min(len),
        CaretKey::Home => *caret = 0,
        CaretKey::End => *caret = len,
        CaretKey::Backspace => {
            if *caret > 0 {
                let start = byte_index(text, *caret - 1);
                let end = byte_index(text, *caret);
                text.replace_range(start..end, "");
                *caret -= 1;
            }
        }
        CaretKey::Delete => {
            if *caret < len {
                let start = byte_index(text, *caret);
                let end = byte_index(text, *caret + 1);
                text.replace_range(start..end, "");
            }
        }
    }
}
