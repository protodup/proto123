use proto123_engine::{DETAIL_MAX_CHARS, StatusArgs, StringKey, fill, text};

#[test]
fn fill_replaces_each_argument_placeholder_with_its_value() {
    let args = StatusArgs {
        name: Some("Budget.ods".to_owned()),
        sheet: Some("Costs 2026".to_owned()),
        count: Some(2),
        total: Some(9),
        limit: Some(100),
        line: Some(7),
        code: Some("io.read"),
        ..StatusArgs::default()
    };
    let out = fill(
        "{name} on {sheet}: {count} of {total} (limit {limit}, line {line}) {code}",
        &args,
    );
    assert_eq!(
        out,
        "Budget.ods on Costs 2026: 2 of 9 (limit 100, line 7) io.read"
    );
}

#[test]
fn kinds_are_catalog_text_joined_with_comma_space() {
    let args = StatusArgs {
        kinds: vec![StringKey::BadgeReady, StringKey::BadgeEdit],
        ..StatusArgs::default()
    };
    assert_eq!(
        fill("Kinds: {kinds}", &args),
        format!(
            "Kinds: {}, {}",
            text(StringKey::BadgeReady),
            text(StringKey::BadgeEdit)
        )
    );
}

#[test]
fn an_absent_argument_leaves_its_placeholder_visible() {
    assert_eq!(
        fill("Opened {name}", &StatusArgs::default()),
        "Opened {name}"
    );
}

#[test]
fn detail_loses_control_characters_and_is_cut_to_the_limit() {
    let raw = format!("a\u{7}b\nc{}", "x".repeat(300));
    let args = StatusArgs::with_detail(&raw);
    let detail = args.detail.expect("detail set");
    assert_eq!(detail.chars().count(), DETAIL_MAX_CHARS);
    assert!(!detail.chars().any(char::is_control));
    assert!(detail.starts_with("abcxxx"));
}

#[test]
fn detail_counts_code_points_not_bytes() {
    let raw = "é".repeat(250);
    let detail = StatusArgs::with_detail(&raw).detail.expect("detail set");
    assert_eq!(detail.chars().count(), DETAIL_MAX_CHARS);
}
