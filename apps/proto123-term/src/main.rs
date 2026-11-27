//! Native terminal front end: crossterm event loop around the shared core. No spreadsheet
//! rules live here; events are translated, mapped by `InputMapper`, and dispatched.

use crossterm::event;
use proto123_engine::{Command, HostKind, Redraw, Session};
use proto123_term::args::{CliAction, USAGE, parse_args};
use proto123_term::effects::Runner;
use proto123_term::guard::TerminalGuard;
use proto123_term::http;
use proto123_term::translate;
use proto123_term::{Batch, dispatch_batch, pump};
use proto123_theme::{CapabilityProfile, GlyphSet, ThemeId};
use proto123_tui::{InputMapper, LayoutMap, RawKind, render};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use std::io::{self, stdout};
use std::process::ExitCode;
use std::time::{Duration, Instant};

/// How often the loop checks for finished fetches while one is running (research R23).
const IO_POLL: Duration = Duration::from_millis(50);

fn main() -> ExitCode {
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    let action = match parse_args(raw_args.iter().map(String::as_str)) {
        Ok(a) => a,
        Err(msg) => {
            eprintln!("proto123-term: {msg}");
            return ExitCode::from(2);
        }
    };
    let (theme_override, glyphs_override) = match action {
        CliAction::Help => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        CliAction::Version => {
            println!("proto123-term {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        CliAction::Run { theme, glyphs } => (theme, glyphs),
    };

    TerminalGuard::install_panic_hook();
    http::install_tls_provider();
    match run(theme_override, glyphs_override) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            // Printed only after the guard has restored the terminal (SC-014).
            eprintln!("proto123-term: {e}");
            ExitCode::from(1)
        }
    }
}

fn run(theme_override: Option<ThemeId>, glyphs_override: Option<GlyphSet>) -> io::Result<()> {
    let start = Instant::now();
    let term_env = std::env::var("TERM").ok();
    let colorterm_env = std::env::var("COLORTERM").ok();
    let profile = CapabilityProfile::detect(term_env.as_deref(), colorterm_env.as_deref());
    let mut session = Session::new(profile.theme(), HostKind::Native);
    if theme_override.is_some() || glyphs_override.is_some() {
        let id = theme_override.unwrap_or_else(|| session.theme().id);
        let glyphs = glyphs_override.or(Some(session.theme().glyphs));
        session.dispatch(Command::SessionSetTheme { id, glyphs });
    }
    let mut mapper = InputMapper::new(session.theme().metrics);
    let mut layout = LayoutMap::default();
    let mut runner = Runner::default();
    {
        let guard = TerminalGuard::enter()?;
        let result = event_loop(&mut session, &mut mapper, &mut layout, &mut runner, start);
        drop(guard);
        result?;
    }
    Ok(())
}

fn event_loop(
    session: &mut Session,
    mapper: &mut InputMapper,
    layout: &mut LayoutMap,
    runner: &mut Runner,
    start: Instant,
) -> io::Result<()> {
    let mut terminal = Terminal::new(CrosstermBackend::new(stdout()))?;
    let size = terminal.size()?;
    let mut pending = vec![RawKind::Resize {
        cols: size.width,
        rows: size.height,
    }];
    loop {
        for kind in pending.drain(..) {
            let t_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
            let raw = proto123_tui::RawEvent { t_ms, kind };
            let batch = dispatch_batch(session, runner, mapper.map(raw, layout, session));
            let resized = matches!(raw.kind, RawKind::Resize { .. });
            if apply(&mut terminal, session, layout, batch, resized)? {
                return Ok(());
            }
        }
        // Results of fetches that finished while the loop was idle or busy with input.
        let batch = pump(session, runner);
        if apply(&mut terminal, session, layout, batch, false)? {
            return Ok(());
        }
        // While a fetch runs, wake up regularly to pick up its result (research R23).
        if runner.in_flight() > 0 && !event::poll(IO_POLL)? {
            continue;
        }
        let ev = event::read()?;
        let t_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
        if let Some(raw) = translate::translate(ev, t_ms) {
            pending.push(raw.kind);
        }
    }
}

/// Repaints as `batch` asks. Returns true when the loop must end.
fn apply(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    session: &Session,
    layout: &mut LayoutMap,
    batch: Batch,
    resized: bool,
) -> io::Result<bool> {
    let redraw = if resized { Redraw::Full } else { batch.redraw };
    if redraw == Redraw::Full {
        terminal.clear()?;
    }
    if redraw != Redraw::None {
        draw(terminal, session, layout)?;
    }
    Ok(batch.quit)
}

fn draw(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    session: &Session,
    layout: &mut LayoutMap,
) -> io::Result<()> {
    let mut next = LayoutMap::default();
    terminal.draw(|frame| {
        next = render(session, frame.area(), frame.buffer_mut());
    })?;
    *layout = next;
    Ok(())
}
