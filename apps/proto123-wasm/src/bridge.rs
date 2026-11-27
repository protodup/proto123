//! wasm-bindgen exports and the Ratzilla canvas. Ratzilla is used for drawing only: all input
//! arrives as raw primitives from `web/host.js` and is interpreted by the shared core.

use crate::translate;
use proto123_engine::{
    Command, Effect, FetchMode, HostKind, IoError, Redraw, Session, StartupConfig, UtcMillis,
};
use proto123_theme::high_contrast;
use proto123_tui::RawEvent;
use proto123_tui::{CellMetrics, InputMapper, LayoutMap, RawKind, render};
use ratatui::Terminal;
use ratzilla::backend::canvas::{CanvasBackend, CanvasBackendOptions};
use ratzilla::backend::cell_sized::CellSized;
use ratzilla::web_sys;
use std::cell::RefCell;
use wasm_bindgen::prelude::*;

struct App {
    parent_id: String,
    session: Session,
    mapper: InputMapper,
    layout: LayoutMap,
    terminal: Terminal<CanvasBackend>,
    metrics: CellMetrics,
    grid_cells: (u16, u16),
    css_size: (u32, u32),
    dpr: f64,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

fn js_err(message: impl std::fmt::Display) -> JsValue {
    JsValue::from_str(&message.to_string())
}

fn combine(a: Redraw, b: Redraw) -> Redraw {
    match (a, b) {
        (Redraw::Full, _) | (_, Redraw::Full) => Redraw::Full,
        (Redraw::Regions, _) | (_, Redraw::Regions) => Redraw::Regions,
        _ => Redraw::None,
    }
}

/// Ratzilla appends a new canvas to its parent on every construction, so the previous one is
/// removed first to keep exactly one `<canvas>` in the page (FR-037, SC-009).
fn remove_previous_canvas(parent_id: &str) -> Result<(), JsValue> {
    let document = web_sys::window()
        .and_then(|w| w.document())
        .ok_or_else(|| js_err("no document"))?;
    if let Some(parent) = document.get_element_by_id(parent_id)
        && let Some(child) = parent.last_element_child()
    {
        parent.remove_child(&child)?;
    }
    Ok(())
}

fn make_terminal(
    parent_id: &str,
    css: (u32, u32),
    dpr: f64,
    theme_metrics: &proto123_theme::GridMetrics,
) -> Result<(Terminal<CanvasBackend>, CellMetrics, bool), JsValue> {
    remove_previous_canvas(parent_id)?;
    let px_w = (f64::from(css.0) * dpr).round() as u32;
    let px_h = (f64::from(css.1) * dpr).round() as u32;
    let options = CanvasBackendOptions::new()
        .grid_id(parent_id)
        .size((px_w, px_h));
    let backend = CanvasBackend::new_with_options(options).map_err(js_err)?;
    let (bw, bh) = backend.cell_size_css_px();
    let (metrics, mismatch) =
        CellMetrics::from_theme(theme_metrics, dpr).reconcile((f64::from(bw), f64::from(bh)));
    let terminal = Terminal::new(backend).map_err(js_err)?;
    Ok((terminal, metrics, mismatch))
}

/// Draws one frame and records its layout map for hit-testing.
fn draw(app: &mut App, full: bool) -> Result<(), JsValue> {
    if full {
        app.terminal.clear().map_err(js_err)?;
    }
    let mut next = LayoutMap::default();
    let session = &app.session;
    app.terminal
        .draw(|frame| {
            next = render(session, frame.area(), frame.buffer_mut());
        })
        .map_err(js_err)?;
    app.layout = next;
    Ok(())
}

/// The result of one event export (contracts/wasm-bridge.md §2). `consumed` tells the host whether
/// to call `preventDefault` on a key (FR-042). `effects` are drained with the host clock.
#[wasm_bindgen]
pub struct Reply {
    announce: Option<String>,
    consumed: bool,
    effects: Vec<WebEffect>,
}

#[wasm_bindgen]
impl Reply {
    pub fn announce(&self) -> Option<String> {
        self.announce.clone()
    }

    pub fn consumed(&self) -> bool {
        self.consumed
    }

    pub fn effects(&self) -> Vec<WebEffect> {
        self.effects.clone()
    }
}

impl Reply {
    fn none() -> Self {
        Self {
            announce: None,
            consumed: false,
            effects: Vec::new(),
        }
    }
}

/// One effect the core asks the page to run. Getters a kind does not carry return `0`, `false`,
/// or `undefined`.
#[wasm_bindgen]
#[derive(Clone)]
pub struct WebEffect {
    inner: Effect,
}

#[wasm_bindgen]
impl WebEffect {
    pub fn kind(&self) -> String {
        match self.inner {
            Effect::PickFile { .. } => "pick",
            Effect::ReadFile { .. } => "readFile",
            Effect::Fetch { .. } => "fetch",
            Effect::CancelFetch { .. } => "cancelFetch",
            Effect::WriteFile { .. } => "writeFile",
            Effect::Download { .. } => "download",
            Effect::Push { .. } => "push",
            Effect::UnsavedChanged(_) => "unsaved",
            Effect::Quit => "quit",
        }
        .to_owned()
    }

    pub fn token(&self) -> f64 {
        match self.inner {
            Effect::PickFile { token, .. }
            | Effect::ReadFile { token, .. }
            | Effect::Fetch { token, .. }
            | Effect::CancelFetch { token }
            | Effect::WriteFile { token, .. }
            | Effect::Push { token, .. } => token as f64,
            Effect::Download { .. } | Effect::UnsavedChanged(_) | Effect::Quit => 0.0,
        }
    }

    pub fn url(&self) -> Option<String> {
        match &self.inner {
            Effect::Fetch { url, .. } => Some(url.clone()),
            _ => None,
        }
    }

    /// The file name of a download or a push.
    pub fn name(&self) -> Option<String> {
        match &self.inner {
            Effect::Download { name, .. } | Effect::Push { name, .. } => Some(name.clone()),
            _ => None,
        }
    }

    /// The media type of a download.
    pub fn mime(&self) -> Option<String> {
        match &self.inner {
            Effect::Download { mime, .. } => Some(mime.clone()),
            _ => None,
        }
    }

    /// The bytes of a download or a push; empty for every other kind.
    pub fn bytes(&self) -> Vec<u8> {
        match &self.inner {
            Effect::Download { bytes, .. } | Effect::Push { bytes, .. } => bytes.clone(),
            _ => Vec::new(),
        }
    }

    pub fn mode(&self) -> Option<String> {
        match self.inner {
            Effect::Fetch {
                mode: FetchMode::SameOrigin,
                ..
            } => Some("same-origin".to_owned()),
            Effect::Fetch {
                mode: FetchMode::Cors,
                ..
            } => Some("cors".to_owned()),
            _ => None,
        }
    }

    pub fn accept(&self) -> Option<String> {
        match self.inner {
            Effect::PickFile { accept, .. } => Some(accept.to_owned()),
            _ => None,
        }
    }

    pub fn max_bytes(&self) -> f64 {
        match self.inner {
            Effect::PickFile { max_bytes, .. }
            | Effect::ReadFile { max_bytes, .. }
            | Effect::Fetch { max_bytes, .. } => max_bytes as f64,
            _ => 0.0,
        }
    }

    pub fn flag(&self) -> bool {
        matches!(self.inner, Effect::UnsavedChanged(true))
    }
}

/// Runs a batch of commands, redraws, and drains the effects the batch queued (host-io §1).
fn finish(
    app: &mut App,
    commands: Vec<Command>,
    consumed: bool,
    now: UtcMillis,
) -> Result<Reply, JsValue> {
    let mut redraw = Redraw::None;
    let mut announce = None;
    for command in commands {
        let out = app.session.dispatch(command);
        redraw = combine(redraw, out.redraw);
        if out.announce.is_some() {
            announce = out.announce;
        }
    }
    let effects = app
        .session
        .take_effects(now)
        .into_iter()
        .map(|inner| WebEffect { inner })
        .collect();
    match redraw {
        Redraw::None => {}
        Redraw::Regions => draw(app, false)?,
        Redraw::Full => draw(app, true)?,
    }
    Ok(Reply {
        announce,
        consumed,
        effects,
    })
}

/// Maps one raw event. The event is consumed when the mapper produced at least one command.
fn apply_raw(app: &mut App, event: RawEvent, now: UtcMillis) -> Result<Reply, JsValue> {
    let commands = app.mapper.map(event, &app.layout, &app.session);
    let consumed = !commands.is_empty();
    finish(app, commands, consumed, now)
}

fn apply_resize(
    app: &mut App,
    css_w: u32,
    css_h: u32,
    mismatch: bool,
    t_ms: u64,
    now: UtcMillis,
) -> Result<Reply, JsValue> {
    let raw =
        translate::resize_with_metrics(&app.metrics, f64::from(css_w), f64::from(css_h), t_ms);
    if let RawKind::Resize { cols, rows } = raw.kind {
        app.grid_cells = (cols, rows);
    }
    if !mismatch {
        return apply_raw(app, raw, now);
    }
    let commands = app
        .mapper
        .map(raw, &app.layout, &app.session)
        .into_iter()
        .map(|cmd| match cmd {
            Command::SessionResize { cols, rows } => Command::SessionResizeWithMetrics {
                cols,
                rows,
                metrics_mismatch: true,
            },
            other => other,
        })
        .collect();
    finish(app, commands, false, now)
}

/// What the page tells the core when it starts (contracts/wasm-bridge.md §2). The fields travel as
/// one object so `start` stays within the argument limit, as `PointerInput` does.
#[wasm_bindgen]
pub struct StartOptions {
    page_href: String,
    initial_file: Option<String>,
    allow_cross_origin: bool,
    has_push: bool,
}

#[wasm_bindgen]
impl StartOptions {
    /// `page_href` is the page address: its `file` query names the file to load, else
    /// `initial_file` does (FR-037). `has_push` says whether the page configured a Push Server
    /// callback (FR-038).
    #[wasm_bindgen(constructor)]
    pub fn new(
        page_href: &str,
        initial_file: Option<String>,
        allow_cross_origin: bool,
        has_push: bool,
    ) -> Self {
        Self {
            page_href: page_href.to_owned(),
            initial_file,
            allow_cross_origin,
            has_push,
        }
    }
}

/// Starts the app inside `parent_id` at the given CSS size and device pixel ratio, then queues the
/// startup load (FR-037). The startup effects leave in this reply.
#[wasm_bindgen]
pub fn start(
    parent_id: &str,
    css_w: u32,
    css_h: u32,
    dpr: f64,
    options: &StartOptions,
    now_ms: f64,
) -> Result<Reply, JsValue> {
    let mut session = Session::new(high_contrast(), HostKind::Web);
    session.start(StartupConfig {
        page_url: (!options.page_href.is_empty()).then(|| options.page_href.clone()),
        initial_file: options.initial_file.clone(),
        allow_cross_origin: options.allow_cross_origin,
        push_configured: options.has_push,
        startup_source: None,
    });
    let theme_metrics = session.theme().metrics;
    let (terminal, metrics, mismatch) =
        make_terminal(parent_id, (css_w, css_h), dpr, &theme_metrics)?;
    let mut app = App {
        parent_id: parent_id.to_owned(),
        session,
        mapper: InputMapper::new(theme_metrics),
        layout: LayoutMap::default(),
        terminal,
        metrics,
        grid_cells: (0, 0),
        css_size: (css_w, css_h),
        dpr,
    };
    let reply = apply_resize(
        &mut app,
        css_w,
        css_h,
        mismatch,
        0,
        UtcMillis(now_ms as u64),
    )?;
    APP.with(|cell| *cell.borrow_mut() = Some(app));
    Ok(reply)
}

/// Forwards one `keydown`.
#[wasm_bindgen]
pub fn on_key(
    key: &str,
    shift: bool,
    ctrl: bool,
    alt: bool,
    meta: bool,
    t_ms: f64,
    now_ms: f64,
) -> Result<Reply, JsValue> {
    let Some(raw) = translate::keydown(key, shift, ctrl, alt, meta, t_ms as u64) else {
        return Ok(Reply::none());
    };
    let now = UtcMillis(now_ms as u64);
    APP.with(|cell| match cell.borrow_mut().as_mut() {
        Some(app) => apply_raw(app, raw, now),
        None => Ok(Reply::none()),
    })
}

/// The browser read the file the pending pick chose (contracts/wasm-bridge.md §2). The core
/// decides whether the token still matters; a stale token changes nothing.
#[wasm_bindgen]
pub fn io_loaded(token: f64, name: &str, bytes: &[u8], now_ms: f64) -> Result<Reply, JsValue> {
    run_io(
        Command::IoLoaded {
            token: token as u64,
            name: name.to_owned(),
            bytes: bytes.to_vec(),
            resolved: None,
        },
        now_ms,
    )
}

/// The browser could not supply the pending file. `code` is one of the `IoError` codes
/// (host-io §4); `http_status` is read only for `http`.
#[wasm_bindgen]
pub fn io_failed(token: f64, code: &str, http_status: u16, now_ms: f64) -> Result<Reply, JsValue> {
    run_io(
        Command::IoFailed {
            token: token as u64,
            error: io_error(code, http_status),
        },
        now_ms,
    )
}

/// The page's callback finished. `ok` reports success; otherwise `message` is the callback's error
/// text, which the core cuts and cleans before it shows it (FR-038).
#[wasm_bindgen]
pub fn io_pushed(
    token: f64,
    ok: bool,
    message: Option<String>,
    now_ms: f64,
) -> Result<Reply, JsValue> {
    let result = if ok {
        Ok(())
    } else {
        Err(message.unwrap_or_default())
    };
    run_io(
        Command::IoPushed {
            token: token as u64,
            result,
        },
        now_ms,
    )
}

/// The user closed the picker without choosing a file.
#[wasm_bindgen]
pub fn io_picker_cancelled(token: f64, now_ms: f64) -> Result<Reply, JsValue> {
    run_io(
        Command::IoPickerCancelled {
            token: token as u64,
        },
        now_ms,
    )
}

fn run_io(command: Command, now_ms: f64) -> Result<Reply, JsValue> {
    let now = UtcMillis(now_ms as u64);
    APP.with(|cell| match cell.borrow_mut().as_mut() {
        Some(app) => finish(app, vec![command], false, now),
        None => Ok(Reply::none()),
    })
}

fn io_error(code: &str, http_status: u16) -> IoError {
    match code {
        "not_found" => IoError::NotFound,
        "permission" => IoError::Permission,
        "exists" => IoError::Exists,
        "invalid_path" => IoError::InvalidPath,
        "no_space" => IoError::NoSpace,
        "io" => IoError::Io,
        "timeout" => IoError::Timeout,
        "http" => IoError::Http {
            status: http_status,
        },
        "too_large" => IoError::TooLarge,
        "cancelled" => IoError::Cancelled,
        // The browser reports `network` for every failed fetch it cannot explain (contract §4).
        _ => IoError::Network,
    }
}

/// One DOM pointer event, built by the page and passed to `on_pointer`. Grouping the fields keeps
/// the export within the argument limit. `kind` is `0` down, `1` move, `2` up, `3` leave (CSS px).
#[wasm_bindgen]
pub struct PointerInput {
    pointer: translate::DomPointer,
    t_ms: u64,
}

#[wasm_bindgen]
impl PointerInput {
    #[wasm_bindgen(constructor)]
    pub fn new(
        kind: u8,
        x: f64,
        y: f64,
        button: i16,
        buttons: u16,
        mods: u8,
        t_ms: f64,
    ) -> PointerInput {
        PointerInput {
            pointer: translate::DomPointer {
                kind,
                x,
                y,
                button,
                buttons,
                mods_bits: mods,
            },
            t_ms: t_ms as u64,
        }
    }
}

/// Forwards one pointer event.
#[wasm_bindgen]
pub fn on_pointer(input: &PointerInput, now_ms: f64) -> Result<Reply, JsValue> {
    let now = UtcMillis(now_ms as u64);
    APP.with(|cell| {
        let mut slot = cell.borrow_mut();
        let Some(app) = slot.as_mut() else {
            return Ok(Reply::none());
        };
        let (cols, rows) = app.grid_cells;
        let Some(raw) = translate::pointer(input.pointer, input.t_ms, &app.metrics, cols, rows)
        else {
            return Ok(Reply::none());
        };
        apply_raw(app, raw, now)
    })
}

/// Forwards a wheel event (`dx`, `dy`).
#[wasm_bindgen]
pub fn on_wheel(dx: f64, dy: f64, mods: u8, t_ms: f64, now_ms: f64) -> Result<Reply, JsValue> {
    let Some(raw) = translate::wheel(dx, dy, mods, t_ms as u64) else {
        return Ok(Reply::none());
    };
    let now = UtcMillis(now_ms as u64);
    APP.with(|cell| match cell.borrow_mut().as_mut() {
        Some(app) => apply_raw(app, raw, now),
        None => Ok(Reply::none()),
    })
}

/// Forwards a canvas size or device-pixel-ratio change; rebuilds the canvas when it changed.
#[wasm_bindgen]
pub fn on_resize(
    css_w: u32,
    css_h: u32,
    dpr: f64,
    t_ms: f64,
    now_ms: f64,
) -> Result<Reply, JsValue> {
    APP.with(|cell| {
        let mut slot = cell.borrow_mut();
        let Some(app) = slot.as_mut() else {
            return Ok(Reply::none());
        };
        let mut mismatch = false;
        if app.css_size != (css_w, css_h) || (app.dpr - dpr).abs() > f64::EPSILON {
            let theme_metrics = app.session.theme().metrics;
            let (terminal, metrics, mm) =
                make_terminal(&app.parent_id, (css_w, css_h), dpr, &theme_metrics)?;
            app.terminal = terminal;
            app.metrics = metrics;
            app.css_size = (css_w, css_h);
            app.dpr = dpr;
            mismatch = mm;
        }
        apply_resize(
            app,
            css_w,
            css_h,
            mismatch,
            t_ms as u64,
            UtcMillis(now_ms as u64),
        )
    })
}
