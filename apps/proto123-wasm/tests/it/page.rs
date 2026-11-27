#[test]
fn web_page_has_one_canvas_one_live_region_and_no_dom_creation_in_js() {
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let html_path = format!("{manifest_dir}/../../web/index.html");
    let js_path = format!("{manifest_dir}/../../web/host.js");

    let html = std::fs::read_to_string(&html_path).expect("read web/index.html");
    let js = std::fs::read_to_string(&js_path).expect("read web/host.js");

    assert_eq!(
        html.matches("<canvas").count(),
        1,
        "expected exactly one <canvas> in {html_path}"
    );
    assert_eq!(
        html.matches("aria-live").count(),
        1,
        "expected exactly one aria-live in {html_path}"
    );
    for forbidden in ["createElement", "appendChild", "innerHTML"] {
        assert!(
            !js.contains(forbidden),
            "forbidden DOM call {forbidden:?} found in {js_path}"
        );
    }
}

#[test]
fn web_page_body_holds_only_the_grid_live_region_download_picker_and_script() {
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let html_path = format!("{manifest_dir}/../../web/index.html");
    let js_path = format!("{manifest_dir}/../../web/host.js");
    let html = std::fs::read_to_string(&html_path).expect("read web/index.html");
    let js = std::fs::read_to_string(&js_path).expect("read web/host.js");

    assert_eq!(
        html.matches(r#"<input id="picker" type="file" hidden>"#)
            .count(),
        1,
        "expected one hidden file picker in {html_path}"
    );
    let body = html
        .split_once("<body>")
        .and_then(|(_, rest)| rest.split_once("</body>"))
        .map(|(body, _)| body)
        .expect("body element");
    let allowed = ["main", "canvas", "div", "a", "input", "script"];
    let mut rest = body;
    while let Some(at) = rest.find('<') {
        rest = &rest[at + 1..];
        let name: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect();
        if !name.is_empty() {
            assert!(
                allowed.contains(&name.as_str()),
                "unexpected <{name}> in body"
            );
        }
    }

    // The pick handler clicks the picker itself, and results go back through the exports.
    assert!(js.contains("handlers.pick"), "pick effect has a handler");
    assert!(
        js.contains("picker.click()"),
        "picker opens inside the event"
    );
    for export in ["io_loaded", "io_failed", "io_picker_cancelled", "io_pushed"] {
        assert!(js.contains(export), "host.js calls {export}");
    }
}
