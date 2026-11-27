use proto123_term::args::{CliAction, PushOptions, USAGE, parse_args};
use proto123_term::guard::TerminalGuard;
use proto123_term::http::PushMethod;
use proto123_theme::{GlyphSet, ThemeId};
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

static RAW_ENABLED: AtomicBool = AtomicBool::new(false);

fn fake_enable_raw() -> io::Result<()> {
    RAW_ENABLED.store(true, Ordering::SeqCst);
    Ok(())
}

fn fake_disable_raw() -> io::Result<()> {
    RAW_ENABLED.store(false, Ordering::SeqCst);
    Ok(())
}

fn assert_restored_sequences(bytes: &[u8]) {
    let text = String::from_utf8_lossy(bytes);
    // Enter sequence: alt screen, hide cursor, enable mouse capture (?1000h/?1002h/?1003h/?1006h).
    assert!(
        text.contains("\x1b[?1049h"),
        "missing EnterAlternateScreen: {text:?}"
    );
    assert!(text.contains("\x1b[?25l"), "missing Hide: {text:?}");
    assert!(
        text.contains("\x1b[?1000h"),
        "missing EnableMouseCapture: {text:?}"
    );
    // Restore sequence: disable mouse capture, show cursor, leave alternate screen.
    assert!(
        text.contains("\x1b[?1000l"),
        "missing DisableMouseCapture: {text:?}"
    );
    assert!(text.contains("\x1b[?25h"), "missing Show: {text:?}");
    assert!(
        text.contains("\x1b[?1049l"),
        "missing LeaveAlternateScreen: {text:?}"
    );
}

#[test]
fn guard_restores_on_normal_drop_and_err() {
    // Normal drop.
    let buf = Arc::new(Mutex::new(Vec::new()));
    {
        let _guard =
            TerminalGuard::enter_with(Arc::clone(&buf), fake_enable_raw, fake_disable_raw).unwrap();
        assert!(RAW_ENABLED.load(Ordering::SeqCst));
    }
    assert!(!RAW_ENABLED.load(Ordering::SeqCst));
    assert_restored_sequences(&buf.lock().unwrap());

    // Early return via Err.
    let buf2 = Arc::new(Mutex::new(Vec::new()));
    let res: io::Result<()> = (|| {
        let _guard =
            TerminalGuard::enter_with(Arc::clone(&buf2), fake_enable_raw, fake_disable_raw)?;
        Err(io::Error::other("simulated loop failure"))
    })();
    assert!(res.is_err());
    assert!(!RAW_ENABLED.load(Ordering::SeqCst));
    assert_restored_sequences(&buf2.lock().unwrap());
}

#[test]
fn guard_restores_on_panic() {
    let buf = Arc::new(Mutex::new(Vec::new()));
    let hook_buf = Arc::clone(&buf);
    let prev = std::panic::take_hook();
    TerminalGuard::install_panic_hook_with(hook_buf, fake_disable_raw);
    let result = std::panic::catch_unwind(|| {
        let _guard =
            TerminalGuard::enter_with(Arc::clone(&buf), fake_enable_raw, fake_disable_raw).unwrap();
        assert!(RAW_ENABLED.load(Ordering::SeqCst));
        panic!("simulated crash");
    });
    std::panic::set_hook(prev);
    assert!(result.is_err());
    assert!(!RAW_ENABLED.load(Ordering::SeqCst));
    assert_restored_sequences(&buf.lock().unwrap());
}

#[test]
fn cli_args_parse_overrides_help_version_and_reject_invalid() {
    assert_eq!(
        parse_args(["--theme", "console16", "--glyphs", "ascii"]),
        Ok(CliAction::Run {
            theme: Some(ThemeId::Console16),
            glyphs: Some(GlyphSet::Ascii),
            startup: None,
            push: None,
        })
    );
    assert_eq!(parse_args(["--help"]), Ok(CliAction::Help));
    assert_eq!(parse_args(["--version"]), Ok(CliAction::Version));
    assert!(parse_args(["--theme", "unknown"]).is_err());
    assert!(parse_args(["--glyphs", "emoji"]).is_err());
    assert!(parse_args(["--bogus"]).is_err());
}

/// The one positional argument is a path or a URL; a second one is a usage error (exit 2).
#[test]
fn one_positional_file_or_url_is_accepted_and_a_second_is_refused() {
    for source in ["budget.ods", "https://example.org/a.ods"] {
        assert!(
            matches!(
                parse_args([source]),
                Ok(CliAction::Run { startup: Some(ref s), .. }) if s == source
            ),
            "{source} is the startup source"
        );
    }
    assert!(parse_args(["a.ods", "b.ods"]).is_err());
    assert!(parse_args(["a.ods", "--theme", "mono", "b.ods"]).is_err());
}

#[test]
fn push_url_must_be_an_absolute_http_or_https_address() {
    assert!(parse_args(["--push-url", "ftp://example.org/a"]).is_err());
    assert!(parse_args(["--push-url", "/relative/path"]).is_err());
    assert!(parse_args(["--push-url", "example.org/a"]).is_err());
    assert_eq!(
        parse_args(["--push-url=https://example.org/save"]),
        Ok(CliAction::Run {
            theme: None,
            glyphs: None,
            startup: None,
            push: Some(PushOptions {
                url: "https://example.org/save".to_owned(),
                method: PushMethod::Put,
                token_env: None,
            }),
        })
    );
}

#[test]
fn push_method_and_token_variable_need_a_push_url() {
    assert!(parse_args(["--push-method", "PUT"]).is_err());
    assert!(parse_args(["--push-token-env", "SAVE_TOKEN"]).is_err());
    assert!(
        parse_args([
            "--push-method",
            "PATCH",
            "--push-url",
            "https://example.org/s"
        ])
        .is_err()
    );
    assert!(matches!(
        parse_args([
            "--push-url",
            "https://example.org/s",
            "--push-method",
            "post",
            "--push-token-env",
            "SAVE_TOKEN",
        ]),
        Ok(CliAction::Run {
            push: Some(PushOptions {
                method: PushMethod::Post,
                token_env: Some(ref var),
                ..
            }),
            ..
        }) if var == "SAVE_TOKEN"
    ));
}

#[test]
fn help_lists_the_push_options() {
    for option in ["--push-url", "--push-method", "--push-token-env"] {
        assert!(USAGE.contains(option), "{option} in the usage text");
    }
}
