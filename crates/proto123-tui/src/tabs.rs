//! The sheet tab bar (Spec 002 FR-006..FR-008; data-model "Tab bar layout"). The visible window
//! is a pure function of the tab names, the active tab, and the width, so drawing and hit
//! targets always agree and no scroll state is kept.

use proto123_theme::GlyphSet;
use std::iter;

/// Longest tab name drawn in full, in characters. Longer names are cut (FR-008).
pub const TAB_NAME_CHARS: usize = 24;

/// The tabs drawn: `first..=last`, and which side hides more tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TabWindow {
    pub first: usize,
    pub last: usize,
    pub left_marker: bool,
    pub right_marker: bool,
}

/// A tab's name as drawn: the name itself, or its first 23 characters and the glyph set's
/// ellipsis when it is longer than `TAB_NAME_CHARS`.
pub fn tab_label(name: &str, glyphs: GlyphSet) -> String {
    if name.chars().count() <= TAB_NAME_CHARS {
        return name.to_owned();
    }
    name.chars()
        .take(TAB_NAME_CHARS - 1)
        .chain(iter::once(glyphs.ellipsis()))
        .collect()
}

/// Cells one tab takes: its label plus the brackets (active) or the padding (inactive).
fn tab_cells(name: &str) -> usize {
    tab_label(name, GlyphSet::Box).chars().count() + 2
}

/// Chooses the tabs to draw in `width` cells, markers included. The window starts at tab 0
/// when every tab through the active one fits; otherwise it grows outward from the active tab,
/// one tab to the right and then one to the left, while the cells last (FR-008). The active tab
/// is always inside the window, even when it alone is wider than `width`.
pub fn tab_window(names: &[&str], active: usize, width: usize) -> TabWindow {
    let count = names.len();
    if count == 0 {
        return TabWindow {
            first: 0,
            last: 0,
            left_marker: false,
            right_marker: false,
        };
    }
    let active = active.min(count - 1);
    let cells: Vec<usize> = names.iter().map(|name| tab_cells(name)).collect();
    let fits = |first: usize, last: usize| {
        let tabs: usize = cells.get(first..=last).map_or(0, |run| run.iter().sum());
        let markers = usize::from(first > 0) + usize::from(last + 1 < count);
        tabs + markers <= width
    };
    let (mut first, mut last) = if fits(0, active) {
        (0, active)
    } else {
        (active, active)
    };
    loop {
        let mut grew = false;
        if last + 1 < count && fits(first, last + 1) {
            last += 1;
            grew = true;
        }
        if first > 0 && fits(first - 1, last) {
            first -= 1;
            grew = true;
        }
        if !grew {
            break;
        }
    }
    TabWindow {
        first,
        last,
        left_marker: first > 0,
        right_marker: last + 1 < count,
    }
}
