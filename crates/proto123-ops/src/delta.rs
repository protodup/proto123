use proto123_calc::CalcBook;
use proto123_coord::{CellAddr, SheetId};
use proto123_model::{CellContent, WorkbookError, Worksheet};

/// One cell change on one sheet: `(sheet, addr, before, after)`.
pub type SheetCellChange = (SheetId, CellAddr, Option<CellContent>, Option<CellContent>);

/// A change to the sheet set. Declared for undo of sheet operations (Spec 002 US2); the
/// planners in this crate do not produce one yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SheetChange {
    Add {
        id: SheetId,
        index: usize,
        name: String,
    },
    /// The inverse of `Add`: removes a sheet that holds no cells.
    Remove {
        id: SheetId,
        index: usize,
        name: String,
    },
    Rename {
        id: SheetId,
        old: String,
        new: String,
    },
}

/// One reversible user action: the cell changes it made on any sheets, plus at most one sheet
/// structure change. It is the unit of undo and redo (Spec 002 data-model "Step").
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Step {
    pub cells: Vec<SheetCellChange>,
    pub structure: Option<SheetChange>,
}

impl Step {
    pub fn is_empty(&self) -> bool {
        self.cells.is_empty() && self.structure.is_none()
    }

    /// Swaps `before` and `after` for every cell, and inverts the structure change, so undo
    /// becomes redo and vice versa.
    pub fn invert(&self) -> Self {
        let cells = self
            .cells
            .iter()
            .map(|(sheet, addr, before, after)| (*sheet, *addr, after.clone(), before.clone()))
            .collect();
        let structure = self.structure.as_ref().map(|change| match change {
            SheetChange::Add { id, index, name } => SheetChange::Remove {
                id: *id,
                index: *index,
                name: name.clone(),
            },
            SheetChange::Remove { id, index, name } => SheetChange::Add {
                id: *id,
                index: *index,
                name: name.clone(),
            },
            SheetChange::Rename { id, old, new } => SheetChange::Rename {
                id: *id,
                old: new.clone(),
                new: old.clone(),
            },
        });
        Self { cells, structure }
    }

    /// Applies this step to `calc` in its forward direction: the sheet-set change first, so the
    /// cell changes can name sheets that the step creates, then the cell changes. Undo applies
    /// `self.invert()`.
    pub fn apply_to(&self, calc: &mut CalcBook) -> Result<(), WorkbookError> {
        match &self.structure {
            None => {}
            Some(SheetChange::Add { id, index, name }) => {
                calc.add_sheet(*index, Worksheet::new(*id, name.clone()))?;
            }
            Some(SheetChange::Remove { id, .. }) => {
                calc.remove_sheet(*id)?;
            }
            Some(SheetChange::Rename { id, new, .. }) => {
                calc.rename_sheet(*id, new)?;
            }
        }
        calc.apply(&self.after_changes());
        Ok(())
    }

    /// Changes to pass to `CalcBook::apply` when applying (doing or redoing) this step.
    pub fn after_changes(&self) -> Vec<(SheetId, CellAddr, Option<CellContent>)> {
        self.cells
            .iter()
            .map(|(sheet, addr, _, after)| (*sheet, *addr, after.clone()))
            .collect()
    }

    /// Changes to pass to `CalcBook::apply` when undoing this step.
    pub fn before_changes(&self) -> Vec<(SheetId, CellAddr, Option<CellContent>)> {
        self.cells
            .iter()
            .map(|(sheet, addr, before, _)| (*sheet, *addr, before.clone()))
            .collect()
    }
}
