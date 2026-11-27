use proto123_model::{Alignment, CellContent};

fn label(text: &str, prefix: Option<char>) -> CellContent {
    CellContent::Label {
        text: text.to_string(),
        align: Alignment::Left,
        prefix,
    }
}

#[test]
fn labels_compare_by_text_and_alignment_not_prefix() {
    assert!(label("abc", Some('\'')).same_content(&label("abc", None)));
    let centred = CellContent::Label {
        text: "abc".to_string(),
        align: Alignment::Center,
        prefix: None,
    };
    assert!(!label("abc", None).same_content(&centred));
    assert!(!label("abc", None).same_content(&label("abd", None)));
}

#[test]
fn numbers_compare_bit_for_bit() {
    assert!(!CellContent::Number(-0.0).same_content(&CellContent::Number(0.0)));
    assert!(CellContent::Number(1.5).same_content(&CellContent::Number(1.5)));
}
