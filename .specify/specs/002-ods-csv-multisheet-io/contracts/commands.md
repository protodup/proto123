# Contract: Commands, Menu Tree, and Bindings (Spec 002)

Extends [Spec 001's command contract](../../001-foundational-mvp/contracts/commands.md). Every Spec 001 command keeps its name and behavior, except as noted under "Changed". `U` = creates one undo step and sets the unsaved flag. Every row is reachable by keyboard and by mouse (constitution gate 2; `docs/parity-checklist.md` is updated to match).

## Sheets

| Name | Params | U | Keyboard | Menu | Mouse |
|---|---|---|---|---|---|
| `sheet.add` | – | ✔ | – | `/Worksheet Add` | click `[+]` |
| `sheet.next` | – | – | `Ctrl+PgDn` (stops at last) | `/Worksheet Next` | click tab |
| `sheet.previous` | – | – | `Ctrl+PgUp` (stops at first) | `/Worksheet Previous` | click tab |
| `sheet.select` | `index` | – | – | – | click tab; click a scroll marker (selects the nearest hidden sheet on that side) |
| `sheet.rename` | opens `Text(SheetName(active))` prefilled with the name | ✔ on submit | – | `/Worksheet Rename` | double-click tab (renames that tab's sheet; it becomes active first) |
| `sheet.hover` | `target?` (tab index, `[+]`, marker) | – | – | – | pointer motion over the tab bar |

- `sheet.add` when 256 sheets exist → status `diag.sheetLimit`, no change (FR-010).
- `sheet.rename` submit runs `Workbook::check_new_name`. A broken rule keeps the prompt open with `diag.sheetName.{empty|tooLong|duplicate|forbiddenChar|quoteAtEdge}` (FR-012, US2 scenario 8). An unchanged name closes the prompt with no undo step.
- Switching (`next`, `previous`, `select`) saves and restores the per-sheet view (FR-002), announces "`{sheet}`, sheet `{pos}` of `{total}`" (FR-045), and creates no undo step (FR-013).

## Files

| Name | Params | U | Keyboard | Menu | Mouse |
|---|---|---|---|---|---|
| `file.newWorkbook` | confirm when **unsaved** (changed condition, FR-015) | clears history | – | `/File New` | click menu |
| `file.open` | web: picker; native: `Text(OpenPath)` | clears history on success | `Ctrl+O` | `/File Open` | click menu |
| `file.loadUrl` | `Text(Url)` prefilled `https://` (web: empty) | clears history on success | – | `/File Load URL` | click menu |
| `file.save` | `Text(SavePath)` prefilled with `proposed_ods_name()` | – (clears unsaved on success unless a step was applied after the bytes were captured) | `Ctrl+S` | `/File Save` | click menu |
| `file.pushServer` | – | – (clears unsaved on success unless a step was applied after the bytes were captured) | – | `/File Push Server` | click menu |
| `app.quit` | native only; refused with `status.ioBusy` while a push is pending; confirm when unsaved (FR-061) | – | `Ctrl+Q` | `/File Quit` (native only) | click menu |

- Open, Load URL, and New show `Confirm(Discard(…))` when `unsaved` is set; `[No]` is focused and is the default (FR-015).
- Save: `.ods` is appended when missing (case-insensitive check). An empty name keeps the prompt open with `diag.fileName.empty`. Native: `WriteFile { path, source: Document.source, overwrite: false }`; the host skips the exists check when the resolved path equals `source` (host-io §2). An `exists` failure opens `Confirm(Overwrite)` with `[No]` as default (FR-017, US1 scenario 4).
- Push Server: not configured → `status.pushNotConfigured`; a load or push already pending → `status.ioBusy` (FR-039, US4 scenario 6).
- `app.quit` on the web is not mapped, so `Ctrl+Q` is not consumed and the browser keeps its own behavior, and the web `File` menu has no `Quit` entry (two static trees chosen by `catalog(HostKind)`, data-model "Menu catalog"). On native, `/File Quit` (`Q`) is the last `File` entry, so Quit is reachable by mouse (AGENTS rule 22) as well as by `Ctrl+Q`.
- Spec 001 handled `Ctrl+Q` inside `proto123-term` and quit only from `READY`. It is now the registered `app.quit`. The `InputMapper` still maps `Ctrl+Q` only in `READY`, so the scope is unchanged.

## I/O results and startup (no menu entry; dispatched by hosts)

| Name | Params | Effect on state |
|---|---|---|
| `session.start` | `StartupConfig` (data-model) | records config; may queue the startup load (FR-037) |
| `io.loaded` | `token, name, bytes, resolved: Option<String>` | decode and replace the workbook, or report the failure; ignored for a stale token |
| `io.failed` | `token, error: IoError` | status reason; clears pending; workbook unchanged (FR-021) |
| `io.written` | `token, resolved_path` | native save succeeded: unsaved = (revision ≠ captured), source=path, name=base, format=Ods |
| `io.pushed` | `token, result: Ok \| Err(message)` | `Ok`: unsaved = (revision ≠ captured); `Err`: shows the message (cut to 200 chars) |
| `io.pickerCancelled` | `token` | no change (US3 scenario 2) |
| `io.cancel` | – | cancels a pending fetch (`Esc` while a fetch is pending, from any mode with no open prompt) |

`IoError` codes: see [host-io.md](host-io.md) §4.

## Changed Spec 001 commands

- `file.newWorkbook`: the confirmation condition is "unsaved changes" (FR-015), not "workbook has content".
- `range.copy` and `range.move`: act on the active sheet. Move also rewrites references on other sheets that name the active sheet (FR-005). One `Step` per command.
- `edit.undo` / `edit.redo`: undo and redo `Step`s, including sheet add and rename. Undoing an add while that sheet is active switches to the sheet before it.
- `cell.commitEdit`: refuses text over 32,767 code points with `diag.textTooLong` and keeps the editor open (FR-063). A canonical-flavour parse now accepts FR-052 syntax and sheet prefixes.
- `Command` derives `Clone`, not `Copy`.

## Menu tree (exact; replaces Spec 001 FR-026; FR-014, FR-016)

```
File       (F)  → New          (N)  file.newWorkbook
                  Open         (O)  file.open
                  Load URL     (L)  file.loadUrl
                  Save         (S)  file.save
                  Push Server  (P)  file.pushServer
                  Quit         (Q)  app.quit          (native only)
Edit       (E)  → Undo         (U)  edit.undo
                  Redo         (R)  edit.redo
Range      (R)  → Erase        (E)  range.erase
                  Copy         (C)  range.copy
                  Move         (M)  range.move
Worksheet  (W)  → Add          (A)  sheet.add
                  Rename       (R)  sheet.rename
                  Next         (N)  sheet.next
                  Previous     (P)  sheet.previous
View       (V)  → Theme        (T)  view.cycleTheme
```

Root order is File, Edit, Range, Worksheet, View (`docs/interaction-spec.md` §1 also lists Help, which stays deferred). `cargo xtask menu-commands` verifies every leaf, every trigger, and every string key, as in Spec 001.

## New string-catalog keys (FR-044; English text decided in `strings.rs`)

Menu labels and descriptions for every new leaf and the `Worksheet` branch; prompts `prompt.savePath`, `prompt.openPath`, `prompt.url`, `prompt.sheetName`, `prompt.confirmDiscard`, `prompt.confirmOverwrite`, `prompt.confirmQuit`; diagnostics `diag.sheetLimit`, `diag.sheetName.*`, `diag.fileName.empty`, `diag.textTooLong`, `diag.url.*` (not http/https, malformed); statuses `status.loading`, `status.loaded`, `status.loadedWithWarning`, `status.saved`, `status.downloaded`, `status.pushing`, `status.pushed`, `status.pushFailed`, `status.pushNotConfigured`, `status.ioBusy`, `status.loadCancelled`, `status.crossOriginRefused`, `status.sheetSwitched`, `status.sheetAdded`, `status.sheetRenamed`; one key per `IoError` code, per `LimitKind`, per unsupported kind (FR-058), and per `LeftOut` kind (R19). Text names formats factually (`.xlsx`, `.ods`), never by product name (FR-060).

## Outcome contract (additions)

- No command reports success it did not achieve. A save or push is reported as done only on `io.written` / `io.pushed(Ok)`. The web download is reported as "started", because the page cannot confirm the user kept the file (FR-015).
- Every failure path (spec SC-009) leaves the `CalcBook`, the `UndoStack`, and `unsaved` equal to their state before the command. Tests compare all three.
