# Contract: Web Host ↔ WebAssembly Bridge (Spec 002 changes)

Extends [Spec 001's bridge](../../001-foundational-mvp/contracts/wasm-bridge.md). The page still has exactly one `<canvas>` and one live region. The only new element is a hidden file input, which holds no cell content (constitution gate 1, FR-041). Decisions: research R7, R9, R24.

## 1. `index.html`

```html
<main id="grid" tabindex="0" aria-label="Proto123 spreadsheet"><canvas></canvas></main>
<div id="live" class="sr-only" aria-live="polite" aria-atomic="true"></div>
<input id="picker" type="file" hidden>
<script src="host.js"></script>
```

The page may define `window.PROTO123_CONFIG` before `host.js` (`docs/web-integration.md` §2, Option B):

| Field | Type | Use |
|---|---|---|
| `initialFileUrl` | string, optional | default file when the page URL has no `?file=` (FR-037) |
| `allowCrossOriginFiles` | boolean, default `false` | FR-036 |
| `onSaveOds` | `async (Uint8Array, string) => void`, optional | Push Server destination (FR-038) |

Other fields are ignored. `theme` from the guide is not part of this slice, and the guide is corrected.

## 2. Exports

Every event export now returns a `Reply` instead of `Option<String>`.

```rust
#[wasm_bindgen] pub struct Reply { /* getters below */ }
impl Reply {
    pub fn announce(&self) -> Option<String>;   // live-region text, as before
    pub fn consumed(&self) -> bool;             // key exports only: preventDefault iff true (FR-042)
    pub fn effects(&self) -> Vec<WebEffect>;    // drained with the host clock (host-io §1)
}

#[wasm_bindgen]
pub fn start(parent_id: &str, css_w: u32, css_h: u32, dpr: f64,
             page_href: &str, initial_file: Option<String>,
             allow_cross_origin: bool, has_push: bool, now_ms: f64) -> Result<Reply, JsValue>;
pub fn on_key(key: &str, shift: bool, ctrl: bool, alt: bool, meta: bool, t_ms: f64, now_ms: f64) -> Result<Reply, JsValue>;
#[wasm_bindgen] pub struct PointerInput;   // new(kind: u8, x, y: f64, button: i16, buttons: u16, mods: u8, t_ms: f64); kind 0 down, 1 move, 2 up, 3 leave
pub fn on_pointer(input: &PointerInput, now_ms: f64) -> Result<Reply, JsValue>;   // grouped to stay within the 7-argument limit
pub fn on_wheel(dx: f64, dy: f64, mods: u8, t_ms: f64, now_ms: f64) -> Result<Reply, JsValue>;
pub fn on_resize(css_w: u32, css_h: u32, dpr: f64, t_ms: f64, now_ms: f64) -> Result<Reply, JsValue>;

pub fn io_loaded(token: f64, name: &str, bytes: &[u8], now_ms: f64) -> Result<Reply, JsValue>;
pub fn io_failed(token: f64, code: &str, http_status: u16, now_ms: f64) -> Result<Reply, JsValue>;
pub fn io_pushed(token: f64, ok: bool, message: Option<String>, now_ms: f64) -> Result<Reply, JsValue>;
pub fn io_picker_cancelled(token: f64, now_ms: f64) -> Result<Reply, JsValue>;
```

- `consumed` is true when the `InputMapper` produced at least one command for the key. `Ctrl+S`, `Ctrl+O`, `Ctrl+PgUp`, `Ctrl+PgDn`, and every key Spec 001 handles are consumed. Unmapped keys (for example `Ctrl+R`, `F5`, `Ctrl+Q`) keep the browser's behavior.
- `token` travels as an `f64`. The core issues tokens below 2⁵³, so they are exact.
- An unknown `code` is treated as `network`.

```rust
#[wasm_bindgen] pub struct WebEffect;   // getters:
// kind(): "pick" | "fetch" | "cancelFetch" | "download" | "push" | "unsaved"
// token(): f64        url(): Option<String>      mode(): Option<String>  ("same-origin" | "cors")
// name(): Option<String>  mime(): Option<String>  accept(): Option<String>
// max_bytes(): f64    flag(): bool  (unsaved)    bytes(): Option<Vec<u8>>  (download, push → Uint8Array)
```

## 3. `host.js` responsibilities (complete list, FR-041)

1. Boot: read `location.href`, `window.PROTO123_CONFIG`, and `Date.now()`; call `start`; run its effects.
2. Forward input as in Spec 001, adding `Date.now()`. On `keydown`, call `preventDefault()` only if `reply.consumed()` is true.
3. Run every effect from every reply, in order:
   - `pick`: set `picker.accept`, then `picker.click()` synchronously. On `change`: check the size against `max_bytes`, call `file.arrayBuffer()`, then `io_loaded`. On `cancel`: `io_picker_cancelled`.
   - `fetch`: `fetch(url, {mode, credentials: "same-origin", signal})`. Read with `response.body.getReader()` and abort past `max_bytes`. Report `io_loaded` (with the last path segment as the name) or `io_failed`.
   - `cancelFetch`: abort the controller for that token.
   - `download`: `URL.createObjectURL(new Blob([bytes], {type: mime}))` and a temporary `<a download>` click, then revoke the URL.
   - `push`: `await config.onSaveOds(bytes, name)`, then `io_pushed`.
   - `unsaved`: add or remove a `beforeunload` handler that calls `event.preventDefault()` (FR-061).
4. Write `reply.announce()` to `#live`.

The host contains no format detection, URL policy, naming, limits, or user-visible text (all come from the core). Expected size: about 170 lines.

## 4. Errors and safety

- An exception thrown by `onSaveOds` becomes `io_pushed(false, message)`. A missing `onSaveOds` means `has_push = false`, so the core never queues `push` (FR-038).
- `?file=` never sets the push destination (FR-038). The page's own script is the only place `onSaveOds` comes from.
- `docs/web-integration.md` is corrected to match: the File menu has no "Save ODS" entry (it is `File → Save`), and loading is described as the core deciding and the host fetching.
