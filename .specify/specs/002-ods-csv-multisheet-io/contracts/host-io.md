# Contract: Host I/O Protocol (both targets)

The shared core never touches files, the network, the clock, or the browser (constitution Principle II, FR-041, FR-043). This protocol is the only way it gets bytes in and out. `apps/proto123-wasm` (with `web/host.js`), `apps/proto123-term`, and the in-memory `FakeHost` in `proto123-testkit` (FR-050) implement it. Decisions: research R7–R9, R23–R25.

## 1. Loop shape

```text
host event ──► InputMapper ──► Session::dispatch(cmd)* ──► Session::take_effects(now) ──► host executes effects
                                                                                              │
host I/O completion ──► Session::dispatch(io.* command) ──► take_effects(now) ──► …  ◄────────┘
```

- `take_effects(now: UtcMillis)` MUST be called after every dispatch batch, in the same event handler. `now` is milliseconds since the Unix epoch in UTC from the host clock (web: `Date.now()`; native: `SystemTime::now()`; tests: a fixed value). Bytes for `WriteFile`, `Download`, and `Push` are built during this call, stamped with `now` (FR-027, FR-028).
- Effects are returned in the order they were queued. The host MUST execute `PickFile` synchronously inside the same user-event handler (spec Edge Cases, "File picker activation").

## 2. Effects (core → host)

| Effect | Fields | Web host | Native host |
|---|---|---|---|
| `PickFile` | `token`, `accept: &'static str` (`.ods,.xlsx,.csv,.tsv,.tab`), `max_bytes` | click the hidden `<input type=file>`; a file over `max_bytes` → `io.failed(too_large)` without reading it; else `io.loaded(token, file.name, bytes, None)`; `cancel` → `io.pickerCancelled` | never queued |
| `ReadFile` | `token`, `path`, `max_bytes` | never queued | resolve `path` against the working directory; check metadata length against `max_bytes`; read; `io.loaded(token, base name, bytes, Some(absolute))` |
| `Fetch` | `token`, `url` (absolute), `mode: SameOrigin \| Cors`, `max_bytes` | `fetch(url, {mode, credentials: "same-origin", signal})`; non-2xx → `io.failed(http, status)`; stream the body, abort past `max_bytes` → `too_large`; `TypeError` → `network` | worker thread, `ureq` GET, 30 s timeout, ≤ 10 redirects, read limit `max_bytes + 1` |
| `CancelFetch` | `token` | `AbortController.abort()` | mark cancelled; drop the late result |
| `WriteFile` | `token`, `path`, `bytes`, `overwrite: bool`, `source: Option<String>` | never queued | resolve; if the target exists, `!overwrite`, and resolved ≠ `source` → `io.failed(exists)`; else write a temp file in the same directory, `sync_all`, rename → `io.written(token, absolute)` |
| `Download` | `name`, `bytes`, `mime` | `Blob` + `<a download=name>` click; no reply (FR-015: the hand-off counts as success) | never queued |
| `Push` | `token`, `name`, `bytes` | `await config.onSaveOds(bytes, name)`; resolve → `io.pushed(Ok)`; reject → `io.pushed(Err(String(err?.message ?? err)))` | worker: `PUT`/`POST` to the configured endpoint (R6 headers); 2xx → `Ok`; else `io.failed(http, status)` or a transport code |
| `UnsavedChanged` | `bool` | add or remove the `beforeunload` listener (FR-061) | ignored |
| `Quit` | – | never queued | leave the loop and restore the terminal |

`max_bytes` is always `ReadLimits::input_bytes` (64 MiB, FR-030, FR-035). Hosts enforce the number the core gives. They never choose limits themselves.

## 3. Results (host → core, as registered commands)

`io.loaded { token, name, bytes, resolved }`, `io.failed { token, error: IoError }`, `io.written { token, resolved_path }`, `io.pushed { token, result }`, `io.pickerCancelled { token }` — see [commands.md](commands.md). A result whose token is not the current pending token (or, for picks, the last pick token) is ignored and changes nothing.

## 4. `IoError` codes

| Code | Meaning | Who sends it |
|---|---|---|
| `not_found` | file or path does not exist | native read |
| `permission` | access denied | native read/write |
| `exists` | target exists and overwrite was not allowed | native write |
| `invalid_path` | not a valid path, or a directory | native read/write |
| `no_space` | disk full | native write |
| `io` | any other file-system error | native |
| `network` | connection, DNS, TLS, or (web) a fetch `TypeError`, which covers cross-origin blocks | both |
| `timeout` | 30-second limit reached | native |
| `http { status }` | non-2xx response | both |
| `too_large` | over `max_bytes` | both |
| `cancelled` | aborted after `CancelFetch` | both (ignored by the core) |

Hosts send codes, never raw OS or library messages. The only free text that reaches the status bar from a host is a web push callback's error message, cut to 200 characters with control characters removed (R25). The native push token never enters the core (FR-040).

## 5. Core-side decisions (not host logic)

- **Format and name**: detection (R18), the document name (base name of `name`, or the last URL path segment, percent-decoded, without its extension), the CSV sheet name (the same base name, or `Sheet1` when empty), and the proposed save name.
- **URL policy** (web): resolve against `page_url`, allow `http`/`https` only, compare origins, and refuse cross-origin URLs unless `allow_cross_origin` (FR-036). A refused startup URL never queues `Fetch`, and the status says cross-origin loading is not allowed by this site (US4 scenario 3).
- **Startup** (FR-037): web uses the `file` query parameter of `page_url`, else `initial_file`; native uses `startup_source` (`http://` or `https://` → `Fetch`, else `ReadFile`). A startup failure leaves the empty workbook and shows the reason.
- **Busy rule** (FR-039): while `pending` is set, `file.open`, `file.loadUrl`, `file.pushServer`, `file.save` (native), and `file.newWorkbook` are refused with `status.ioBusy`. While a `Push` is pending, `app.quit` is also refused with `status.ioBusy`; the 30-second HTTP timeout bounds the wait, and a pending `Fetch` does not block Quit. While a `Fetch` or `ReadFile` is pending, every mutating command (entry commit, Range commands, sheet add and rename, undo, redo) is also refused with `status.ioBusy`; navigation, selection, menus, and `Esc` (which cancels a fetch) stay available. While a `Push` or `WriteFile` is pending, editing stays available, and success clears `unsaved` only if `Document.revision` did not change after the bytes were captured. A web save is never pending.

## 6. `FakeHost` (testkit)

`FakeHost { files: BTreeMap<String, Vec<u8>>, urls: BTreeMap<String, Response>, picks: VecDeque<Option<(String, Vec<u8>)>>, push: PushBehavior, clock: UtcMillis }` executes effects synchronously and records every effect it saw. The shared scenarios for User Stories 1–3, 5, and 8 run with `HostKind::Web` and `HostKind::Native` through each app's input translation and must end in the same workbook and session state (SC-012), except for the FR-051 differences, which are asserted explicitly.
