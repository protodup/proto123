# Contract: `proto123-term` Command Line, I/O, and Quit (Spec 002 changes)

Extends [Spec 001's native contract](../../001-foundational-mvp/contracts/native-cli.md). Decisions: research R6, R23.

## Invocation

```text
proto123-term [OPTIONS] [FILE|URL]

Options:
  --theme <high-contrast|console16|mono>  Override detected color theme
  --glyphs <box|ascii>                    Override detected border glyph set
  --push-url <URL>                        Enable File → Push Server to this http(s) endpoint
  --push-method <PUT|POST>                Method for --push-url (default PUT)
  --push-token-env <VAR>                  Send "Authorization: Bearer $VAR" when VAR is set
  -h, --help                              Show this help message
  -V, --version                           Show version
```

- One optional positional argument: a path, or an `http://`/`https://` URL, loaded at startup (FR-037). A second positional argument is a usage error (exit 2).
- `--push-url` must be absolute `http`/`https`, otherwise usage error. `--push-method` and `--push-token-env` without `--push-url` are usage errors. An unset or empty `VAR` sends no `Authorization` header, and the app prints nothing about it.
- The token is read once from the environment into adapter memory. It is never passed to the core, printed, or included in any error text (FR-040). The endpoint URL is never shown in the status bar either; push results name only the document.
- The push destination cannot be set by file content or a URL (FR-038).

## Startup

As in Spec 001, then `session.start(StartupConfig { push_configured, startup_source, .. })` with `HostKind::Native`, and the effects are run. A failed startup load leaves the empty workbook with the reason in the status bar. The app keeps running.

## Loop (R23)

- No pending I/O: block on `crossterm::event::read()`.
- Fetch or push pending: alternate `event::poll(50 ms)` with `try_recv()` on the worker channel, and dispatch `io.*` results as they arrive.
- Local `ReadFile` and `WriteFile` run inline. Their result is dispatched before the next input event.
- After every dispatch batch: `take_effects(SystemTime::now())`, run the effects, and redraw if needed.

## File system rules

- Relative paths resolve against the process working directory. `io.loaded` and `io.written` report the absolute path, which becomes the document source (used for the overwrite check, FR-017).
- Saves go to `<target>.proto123-tmp-<pid>` in the target's directory, then `sync_all`, then `rename`. On any error the temp file is removed and the existing target is untouched (FR-021).
- A directory as the target → `invalid_path`.

## Quit

- `Ctrl+Q` in `READY` and `/File Quit` dispatch `app.quit`. With no unsaved changes it queues `Effect::Quit`. With unsaved changes it opens `Confirm(Quit)`, with `[No]` as the default (FR-061).
- Exit, the terminal guard, and the exit codes are unchanged from Spec 001. A fetch worker still running at exit is abandoned: its thread is detached, and the process exit ends it. A push worker never is, because `app.quit` is refused with `status.ioBusy` while a push is pending (host-io §5).
