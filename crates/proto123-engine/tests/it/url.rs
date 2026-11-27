//! URL policy tests (T076; research R9, contracts/host-io.md §5): RFC 3986 resolution,
//! origins, schemes, malformed input, and the document name and file parameter.

use proto123_engine::url::{Url, UrlError, percent_decode};

#[test]
fn resolves_the_rfc_3986_examples() {
    let base = Url::parse("http://a/b/c/d;p?q").expect("base");
    let cases = [
        ("g:h", None),
        ("g", Some("http://a/b/c/g")),
        ("./g", Some("http://a/b/c/g")),
        ("g/", Some("http://a/b/c/g/")),
        ("/g", Some("http://a/g")),
        ("//g", Some("http://g/")),
        ("?y", Some("http://a/b/c/d;p?y")),
        ("g?y", Some("http://a/b/c/g?y")),
        ("#s", Some("http://a/b/c/d;p?q#s")),
        ("../g", Some("http://a/b/g")),
        ("../../../g", Some("http://a/g")),
        ("./../g", Some("http://a/b/g")),
        ("g/./h", Some("http://a/b/c/g/h")),
        ("g/../h", Some("http://a/b/c/h")),
        ("..", Some("http://a/b/")),
        (".", Some("http://a/b/c/")),
    ];
    for (reference, expected) in cases {
        let got = base.resolve(reference);
        match expected {
            Some(text) => assert_eq!(
                got.map(|u| u.to_string()),
                Ok(text.to_owned()),
                "reference {reference:?}"
            ),
            None => assert_eq!(got, Err(UrlError::Scheme), "reference {reference:?}"),
        }
    }
}

#[test]
fn origin_uses_default_ports_and_lower_case_hosts() {
    let a = Url::parse("https://Example.org/x").expect("a");
    assert!(a.same_origin(&Url::parse("https://example.org:443/y").expect("b")));
    assert!(!a.same_origin(&Url::parse("https://example.org:8443/y").expect("c")));
    assert!(!a.same_origin(&Url::parse("http://example.org/y").expect("d")));
    assert!(!a.same_origin(&Url::parse("https://sub.example.org/y").expect("e")));
    let http = Url::parse("http://example.org").expect("f");
    assert!(http.same_origin(&Url::parse("http://EXAMPLE.org:80/").expect("g")));
}

#[test]
fn a_non_ascii_host_never_matches_the_page_origin() {
    let page = Url::parse("https://exämple.org/").expect("page");
    let same = Url::parse("https://exämple.org/a.ods").expect("same");
    assert!(!page.same_origin(&same));
    assert!(!same.same_origin(&same));
}

#[test]
fn only_http_and_https_are_accepted() {
    assert_eq!(Url::parse("ftp://example.org/a.ods"), Err(UrlError::Scheme));
    assert_eq!(Url::parse("file:///tmp/a.ods"), Err(UrlError::Scheme));
    assert_eq!(Url::parse("example.org/a.ods"), Err(UrlError::Malformed));
    assert!(Url::parse("HTTPS://example.org/a.ods").is_ok());
}

#[test]
fn malformed_addresses_are_refused() {
    for text in [
        "http://",
        "http:///path",
        "http://host:99999/",
        "http://host:x/",
        "http://user@host/",
        "http://[::1]/",
        "http://ho st/",
        "http://host/\n",
    ] {
        assert_eq!(Url::parse(text), Err(UrlError::Malformed), "{text:?}");
    }
}

#[test]
fn document_name_is_the_decoded_last_segment_without_extension() {
    let url = Url::parse("https://example.org/files/My%20Budget.final.ods?v=2#top").expect("u");
    assert_eq!(url.document_name(), "My Budget.final");
    let bare = Url::parse("https://example.org/").expect("b");
    assert_eq!(bare.document_name(), "workbook");
    assert_eq!(
        Url::parse("https://example.org/%zz.ods")
            .expect("bad")
            .document_name(),
        "%zz"
    );
}

#[test]
fn query_parameter_is_percent_decoded() {
    let url = Url::parse("https://example.org/app?x=1&file=sheets%2Fjan%20q1.ods").expect("u");
    assert_eq!(
        url.query_param("file").as_deref(),
        Some("sheets/jan q1.ods")
    );
    assert_eq!(url.query_param("missing"), None);
}

#[test]
fn fragment_never_leaves_the_page() {
    let url = Url::parse("https://example.org/a.ods?q=1#part").expect("u");
    assert_eq!(url.without_fragment(), "https://example.org/a.ods?q=1");
    let plain = Url::parse("https://example.org/a.ods").expect("p");
    assert_eq!(plain.without_fragment(), "https://example.org/a.ods");
}

#[test]
fn percent_decoding_rejects_bad_escapes_and_invalid_utf8() {
    assert_eq!(percent_decode("a%20b").as_deref(), Some("a b"));
    assert_eq!(percent_decode("a%2"), None);
    assert_eq!(percent_decode("%FF"), None);
    assert_eq!(percent_decode("%C3%A9").as_deref(), Some("é"));
}
