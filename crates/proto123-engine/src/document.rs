//! Workbook-level state that is not cell content (Spec 002 data-model "Document"): where the
//! document came from, its name, and whether it differs from what was last saved (FR-015).

use crate::io::Intent;
use crate::session::Session;
use proto123_calc::CalcBook;
use proto123_model::Workbook;
use proto123_ops::UndoStack;

/// Where the document was read from. `Path` holds the host-resolved absolute path (native).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    None,
    Path(String),
    Picked(String),
    Url(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceFormat {
    New,
    Ods,
    Xlsx,
    Csv,
    Tsv,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    /// Base name without extension; `workbook` for a new workbook.
    pub name: String,
    pub source: Source,
    pub format: SourceFormat,
    /// True when the content differs from the last saved or loaded state.
    pub unsaved: bool,
    /// Incremented on every applied undoable step, including undo and redo. Saves capture it so
    /// a save completed after a later edit does not clear `unsaved` (FR-015).
    pub revision: u64,
}

impl Document {
    /// A new, empty, saved workbook.
    pub fn new() -> Self {
        Self {
            name: "workbook".to_owned(),
            source: Source::None,
            format: SourceFormat::New,
            unsaved: false,
            revision: 0,
        }
    }

    /// The default save name (FR-017, FR-059).
    pub fn proposed_ods_name(&self) -> String {
        format!("{}.ods", self.name)
    }
}

impl Default for Document {
    fn default() -> Self {
        Self::new()
    }
}

impl Session {
    pub fn document(&self) -> &Document {
        &self.doc
    }

    /// Records one applied undoable step: the revision advances and the document is unsaved.
    pub(crate) fn record_step(&mut self) {
        self.doc.revision += 1;
        self.set_unsaved(true);
    }

    /// Sets the unsaved flag, queueing `UnsavedChanged` on each transition only.
    pub(crate) fn set_unsaved(&mut self, unsaved: bool) {
        if self.doc.unsaved != unsaved {
            self.doc.unsaved = unsaved;
            self.queue(Intent::UnsavedChanged(unsaved));
        }
    }

    /// Replaces the whole document with `workbook` and the identity in `document` (New, or a load
    /// that succeeded). The document starts saved, the undo history is cleared, and the cursor
    /// returns to A1 of the first sheet. The revision keeps counting up, so a save started before
    /// the replacement can never mark the new document saved.
    pub fn replace_workbook(&mut self, workbook: Workbook, document: Document) {
        let (calc, _report) = CalcBook::from_workbook(workbook);
        *self.calc_mut() = calc;
        *self.undo_mut() = UndoStack::new();
        self.reset_view();
        let was_unsaved = self.doc.unsaved;
        self.doc = Document {
            unsaved: false,
            revision: self.doc.revision + 1,
            ..document
        };
        if was_unsaved {
            self.queue(Intent::UnsavedChanged(false));
        }
    }

    /// Replaces the document with an empty workbook (the `file.newWorkbook` path).
    pub(crate) fn reset_workbook(&mut self) {
        self.replace_workbook(Workbook::new(), Document::new());
    }
}
