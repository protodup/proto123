//! Worksheets (Spec 002 US2): per-sheet views (FR-002), switching, add, rename, tab hover, and
//! the span normalisation that puts reversed across-sheet references into tab order (FR-062).
//! The session's `active`, `anchor`, and `viewport` belong to the active sheet; switching saves
//! them under the old sheet and restores the new one's.

use crate::prompt::TextKind;
use crate::session::{Mode, Session, Status, StatusArgs, StatusKind, Viewport};
use crate::strings::StringKey;
use proto123_coord::{CellAddr, SheetId};
use proto123_formula::{Formula, SheetRef};
use proto123_model::{MAX_NAME_CHARS, MAX_SHEETS, NameRule, Workbook};
use proto123_ops::{SheetChange, Step, add_sheet, rename_sheet};
use std::collections::HashMap;

/// The cursor and scroll position kept for one sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SheetView {
    pub active: CellAddr,
    pub anchor: Option<CellAddr>,
    pub viewport: Viewport,
}

impl SheetView {
    /// The view of a sheet that has never been shown: cell A1, no selection, scrolled to the origin.
    pub const FRESH: Self = Self {
        active: CellAddr::ORIGIN,
        anchor: None,
        viewport: Viewport { left: 0, top: 0 },
    };
}

/// Saved views of every sheet that is not active.
pub type SavedViews = HashMap<SheetId, SheetView>;

/// Where the pointer rests on the tab bar (contracts/commands.md `sheet.hover`). Only the
/// highlight depends on it; no command reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetHit {
    /// The tab at this tab-order index.
    Tab(usize),
    /// The `[+]` button.
    Add,
    /// The scroll marker on the left (hidden tabs before the window).
    MarkerLeft,
    /// The scroll marker on the right (hidden tabs after the window).
    MarkerRight,
}

/// Puts the ends of every across-sheet span in tab order, so `Mar:Jan!B2` reads as `Jan:Mar!B2`
/// (FR-062). Names that do not resolve keep their written order; they are `#REF!` anyway.
pub(crate) fn normalize_spans(book: &Workbook, formula: Formula) -> Formula {
    let position = |name: &SheetRef| book.find(&name.name).and_then(|id| book.index_of(id));
    formula.map_across(&|first, last| match (position(first), position(last)) {
        (Some(a), Some(b)) if a > b => (last.clone(), first.clone()),
        _ => (first.clone(), last.clone()),
    })
}

/// The status-bar message for a sheet name the rules refuse (FR-012).
fn name_rule_status(rule: NameRule) -> Status {
    let (key, args) = match rule {
        NameRule::Empty => (StringKey::DiagSheetNameEmpty, StatusArgs::default()),
        NameRule::TooLong => (
            StringKey::DiagSheetNameTooLong,
            StatusArgs {
                limit: Some(MAX_NAME_CHARS),
                ..StatusArgs::default()
            },
        ),
        NameRule::Duplicate => (StringKey::DiagSheetNameDuplicate, StatusArgs::default()),
        NameRule::ForbiddenChar(c) => (
            StringKey::DiagSheetNameForbiddenChar,
            StatusArgs {
                detail: Some(c.to_string()),
                ..StatusArgs::default()
            },
        ),
        NameRule::QuoteAtEdge => (StringKey::DiagSheetNameQuoteAtEdge, StatusArgs::default()),
    };
    Status {
        key,
        args,
        hint: None,
        kind: StatusKind::Error,
    }
}

impl Session {
    /// Makes `id` the active sheet, saving the current view and restoring the saved view of `id`
    /// (or a fresh one). Returns false, changing nothing, when `id` is already active, is not in
    /// the workbook, or a mode other than `READY` is open. Creates no undo step (FR-013).
    pub fn switch_sheet(&mut self, id: SheetId) -> bool {
        if id == self.active_sheet()
            || self.mode() != Mode::Ready
            || self.calc().workbook().sheet(id).is_none()
        {
            return false;
        }
        self.activate_sheet(id);
        true
    }

    /// The 1-based position of the active sheet and the sheet count, for announcements.
    pub fn sheet_position(&self) -> (usize, usize) {
        let workbook = self.calc().workbook();
        let index = workbook.index_of(self.active_sheet()).unwrap_or(0);
        (index + 1, workbook.sheets().len())
    }

    /// The pointer position on the tab bar, for the hover highlight.
    pub fn sheet_hover(&self) -> Option<SheetHit> {
        self.sheet_hover
    }

    /// `sheet.hover`: records where the pointer rests on the tab bar. Creates no undo step.
    pub(crate) fn set_sheet_hover(&mut self, hit: Option<SheetHit>) {
        self.sheet_hover = hit;
    }

    /// Saves the active view and makes `id` active with its saved view (or a fresh one). The
    /// caller has checked that `id` exists and that switching is allowed.
    fn activate_sheet(&mut self, id: SheetId) {
        let outgoing = self.current_view();
        let outgoing_sheet = self.active_sheet();
        self.views_mut().insert(outgoing_sheet, outgoing);
        let incoming = self.views_mut().remove(&id).unwrap_or(SheetView::FRESH);
        self.set_active_sheet_raw(id);
        self.set_active_raw(incoming.active);
        self.set_anchor(incoming.anchor);
        self.set_viewport(incoming.viewport.left, incoming.viewport.top);
    }

    fn current_view(&self) -> SheetView {
        SheetView {
            active: self.active(),
            anchor: self.anchor(),
            viewport: self.viewport(),
        }
    }

    /// `Ctrl+PgDn` / `Ctrl+PgUp` and the `/Worksheet` Next and Previous leaves. Stops at the
    /// first and last sheet without wrapping.
    pub(crate) fn sheet_step(&mut self, delta: isize) {
        let workbook = self.calc().workbook();
        let Some(index) = workbook.index_of(self.active_sheet()) else {
            return;
        };
        let Some(target) = index.checked_add_signed(delta) else {
            return;
        };
        if target < workbook.sheets().len() {
            self.sheet_select(target);
        }
    }

    /// Switches to the sheet at tab-order `index` and announces it (FR-045).
    pub(crate) fn sheet_select(&mut self, index: usize) {
        let Some(sheet) = self.calc().workbook().sheets().get(index) else {
            return;
        };
        let (id, name) = (sheet.id, sheet.name.clone());
        if !self.switch_sheet(id) {
            return;
        }
        let (position, total) = self.sheet_position();
        self.set_status(Status {
            key: StringKey::StatusSheetSwitched,
            args: StatusArgs {
                sheet: Some(name),
                count: Some(position),
                total: Some(total),
                ..StatusArgs::default()
            },
            hint: None,
            kind: StatusKind::Info,
        });
    }

    /// `sheet.add`: appends the smallest unused `SheetN` and activates it (FR-010). Refused at
    /// `MAX_SHEETS` with `diag.sheetLimit`. Returns true when the workbook changed.
    pub(crate) fn sheet_add(&mut self) -> bool {
        if self.mode() != Mode::Ready || self.blocks_mutation() {
            return false;
        }
        let count = self.calc().workbook().sheets().len();
        if count >= MAX_SHEETS {
            self.set_status(Status {
                key: StringKey::DiagSheetLimit,
                args: StatusArgs {
                    limit: Some(MAX_SHEETS),
                    ..StatusArgs::default()
                },
                hint: None,
                kind: StatusKind::Error,
            });
            return false;
        }
        let id = self.calc_mut().alloc_sheet_id();
        let name = self.calc().workbook().next_default_name();
        let step = add_sheet(id, count, name.clone());
        if !self.commit_structure(step) {
            return false;
        }
        self.activate_sheet(id);
        let (position, total) = self.sheet_position();
        self.set_status(Status {
            key: StringKey::StatusSheetAdded,
            args: StatusArgs {
                sheet: Some(name),
                count: Some(position),
                total: Some(total),
                ..StatusArgs::default()
            },
            hint: None,
            kind: StatusKind::Info,
        });
        true
    }

    /// `sheet.rename` on the active sheet, or on the tab a double-click selected first.
    pub(crate) fn sheet_rename(&mut self) {
        if self.mode() != Mode::Ready || self.blocks_mutation() {
            return;
        }
        let id = self.active_sheet();
        let Some(name) = self.calc().workbook().sheet(id).map(|s| s.name.clone()) else {
            return;
        };
        self.open_text_prompt(TextKind::SheetName(id), name);
    }

    /// The rename prompt was submitted (FR-012). A broken rule keeps the prompt open; an unchanged
    /// name closes it with no undo step. Returns true when the workbook changed.
    pub(crate) fn submit_sheet_name(&mut self, id: SheetId, name: &str) -> bool {
        let Some(current) = self.calc().workbook().sheet(id).map(|s| s.name.clone()) else {
            self.close_prompt_now();
            return false;
        };
        if name == current {
            self.close_prompt_now();
            return false;
        }
        if let Err(rule) = self.calc().workbook().check_new_name(name, Some(id)) {
            self.set_status(name_rule_status(rule));
            return false;
        }
        self.close_prompt_now();
        let step = rename_sheet(self.calc(), id, name);
        if !self.commit_structure(step) {
            return false;
        }
        self.set_status(Status {
            key: StringKey::StatusSheetRenamed,
            args: StatusArgs {
                sheet: Some(name.to_owned()),
                ..StatusArgs::default()
            },
            hint: None,
            kind: StatusKind::Info,
        });
        true
    }

    fn close_prompt_now(&mut self) {
        self.set_prompt(None);
        self.set_mode(Mode::Ready);
    }

    /// Applies a sheet-set step and records it as one undo step. Returns false, changing
    /// nothing, when the calculation refuses the change.
    fn commit_structure(&mut self, step: Step) -> bool {
        if step.apply_to(self.calc_mut()).is_err() {
            self.set_status(Status {
                key: StringKey::DiagSheetChangeRefused,
                args: StatusArgs::default(),
                hint: None,
                kind: StatusKind::Error,
            });
            return false;
        }
        self.undo_mut().push(step);
        self.record_step();
        true
    }

    /// Prepares the view for an undo or redo of `step`'s sheet-set change. Undoing an add of the
    /// active sheet first switches to the sheet before it (US2 scenario 5), and a removed sheet
    /// keeps no saved view.
    pub(crate) fn before_structure_change(&mut self, step: &Step) {
        let Some(SheetChange::Remove { id, index, .. }) = &step.structure else {
            return;
        };
        if *id == self.active_sheet() {
            let before = self
                .calc()
                .workbook()
                .sheets()
                .get(index.saturating_sub(1))
                .map(|s| s.id);
            if let Some(before) = before {
                self.activate_sheet(before);
            }
        }
        self.views_mut().remove(id);
    }
}
