use proto123_coord::{CellRange, RefAddr};
use proto123_formula::{Expr, Flavour, Formula, MoveHost, RefRemap};
use proto123_value::ErrorKind;

fn parse(body: &str) -> Formula {
    Formula::parse(body, Flavour::Canonical).unwrap()
}

fn ref_addr(s: &str) -> RefAddr {
    RefAddr::parse(s).unwrap()
}

#[test]
fn shifted_preserves_dollar_flags_and_turns_off_grid_into_ref_error() {
    let f = parse("A1+$B1+C$2+$D$3+SUM(A1:B2)");
    let shifted = f.shifted(1, 2);
    assert_eq!(shifted.canonical, "=B3+$B3+D$2+$D$3+SUM(B3:C4)");

    // Shifting left from A1 leaves the grid -> #REF!.
    let left = f.shifted(-1, 0);
    assert_eq!(left.canonical, "=#REF!+$B1+B$2+$D$3+SUM(#REF!)");

    // Moving past XFD1048576 also becomes #REF!.
    let edge = parse("XFD1").shifted(1, 0);
    assert_eq!(edge.expr, Expr::ErrorLit(ErrorKind::Ref));
    assert_eq!(edge.canonical, "=#REF!");
}

#[test]
fn remap_handles_keep_to_and_invalid() {
    let f = parse("A1+B2+SUM(C1:D2)");
    let rewritten = f.remap(&|r| {
        if r.addr == ref_addr("A1").addr {
            RefRemap::To(ref_addr("Z9"))
        } else if r.addr == ref_addr("B2").addr {
            RefRemap::Invalid
        } else {
            RefRemap::Keep
        }
    });
    assert_eq!(rewritten.canonical, "=Z9+#REF!+SUM(C1:D2)");

    // Invalid endpoint inside a range invalidates the range to #REF!.
    let rng = f.remap(&|r| {
        if r.addr == ref_addr("D2").addr {
            RefRemap::Invalid
        } else {
            RefRemap::Keep
        }
    });
    assert_eq!(rng.canonical, "=A1+B2+SUM(#REF!)");
}

// ---- Spec 002 rename and move rules (contracts/formula-grammar.md §5, FR-005, FR-011) ----

#[test]
fn rename_keeps_quoting_rules_and_dollar_flags() {
    let f = parse("'Costs 2026'!B2*2");
    let renamed = f.rename_sheet("Costs 2026", "Costs").unwrap();
    assert_eq!(renamed.canonical, "=Costs!B2*2");

    let f = parse("SUM(Jan:Mar!B2)");
    let renamed = f.rename_sheet("Mar", "Q1 end").unwrap();
    assert_eq!(renamed.canonical, "=SUM(Jan:'Q1 end'!B2)");

    let f = parse("$Sheet2!A1");
    assert_eq!(f.rename_sheet("Sheet2", "X").unwrap().canonical, "=$X!A1");
}

#[test]
fn rename_is_none_when_the_name_is_absent_and_ignores_case() {
    assert_eq!(parse("A1+1").rename_sheet("Sheet2", "X"), None);
    assert_eq!(
        parse("sheet2!A1")
            .rename_sheet("SHEET2", "X")
            .unwrap()
            .canonical,
        "=X!A1"
    );
}

#[test]
fn sheet_names_list_each_name_once() {
    let f = parse("Jan:Mar!B2+Jan!A1+'q x'!C3");
    assert_eq!(f.sheet_names(), vec!["Jan", "Mar", "q x"]);
}

#[test]
fn range_move_redirects_sheetless_references_only_on_the_moved_sheet() {
    let src = CellRange::parse("A1:A1").unwrap();
    let dest = CellRange::parse("B1:B1").unwrap();
    let f = parse("A1+S!A1");

    // Host is not the moved sheet: the sheet-less A1 stays, the reference naming S moves.
    let other_host = MoveHost {
        host_is_moved_sheet: false,
        moved_sheet: "S",
    };
    assert_eq!(
        f.remap_move(src, 1, 0, dest, other_host).canonical,
        "=A1+S!B1"
    );

    // Host is the moved sheet: both move.
    let moved_host = MoveHost {
        host_is_moved_sheet: true,
        moved_sheet: "S",
    };
    assert_eq!(
        f.remap_move(src, 1, 0, dest, moved_host).canonical,
        "=B1+S!B1"
    );
}
