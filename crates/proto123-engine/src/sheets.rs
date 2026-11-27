//! Per-sheet views (Spec 002 FR-002). The session's `active`, `anchor`, and `viewport` belong to
//! the active sheet; switching saves them under the old sheet and restores the new one's.

use crate::session::{Mode, Session, Viewport};
use proto123_coord::{CellAddr, SheetId};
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
        let outgoing = self.current_view();
        let outgoing_sheet = self.active_sheet();
        self.views_mut().insert(outgoing_sheet, outgoing);
        let incoming = self.views_mut().remove(&id).unwrap_or(SheetView::FRESH);
        self.set_active_sheet_raw(id);
        self.set_active_raw(incoming.active);
        self.set_anchor(incoming.anchor);
        self.set_viewport(incoming.viewport.left, incoming.viewport.top);
        true
    }

    fn current_view(&self) -> SheetView {
        SheetView {
            active: self.active(),
            anchor: self.anchor(),
            viewport: self.viewport(),
        }
    }
}
