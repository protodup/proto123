//! L2 reversible operations: atomic Erase/Copy/Move/SetCell deltas and the Undo/Redo stack.

mod delta;
mod ops;
mod undo;

pub use delta::{SheetCellChange, SheetChange, Step};
pub use ops::{Op, add_sheet, rename_sheet};
pub use undo::{DEFAULT_CAPACITY, UndoStack};
