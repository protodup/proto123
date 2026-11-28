//! The central English string catalog (FR-027). Every user-visible string the engine
//! produces is a key here; `text` is the only place literals live.

/// Fills every `{name}` placeholder of `template` whose value is present in `args` (research
/// R25). Absent values leave their placeholder as written, so a missing argument is visible in
/// the output rather than silently blank.
pub fn fill(template: &str, args: &crate::session::StatusArgs) -> String {
    let mut out = template.to_owned();
    let mut put = |name: &str, value: Option<String>| {
        if let Some(value) = value {
            out = out.replace(&format!("{{{name}}}"), &value);
        }
    };
    put("name", args.name.clone());
    put("sheet", args.sheet.clone());
    put("count", args.count.map(|n| n.to_string()));
    put("total", args.total.map(|n| n.to_string()));
    put("limit", args.limit.map(|n| n.to_string()));
    put("line", args.line.map(|n| n.to_string()));
    if !args.kinds.is_empty() {
        let joined: Vec<&str> = args.kinds.iter().map(|k| text(*k)).collect();
        put("kinds", Some(joined.join(", ")));
    }
    put("code", args.code.map(str::to_owned));
    put("detail", args.detail.clone());
    out
}

/// Keys for user-visible text. Templates use `{…}` placeholders filled from `StatusArgs`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StringKey {
    BadgeReady,
    BadgeValue,
    BadgeLabel,
    BadgeEdit,
    BadgePoint,
    BadgeMenu,
    BadgeDialog,
    DiagSyntax,
    DiagUseQuoteForText,
    DiagInvalidRange,
    DiagMoveOutOfGrid,
    DiagFontMetricsMismatch,
    StatusNothingToUndo,
    StatusIoNotFound,
    StatusIoPermission,
    StatusIoExists,
    StatusIoInvalidPath,
    StatusIoNoSpace,
    StatusIoIo,
    StatusIoNetwork,
    StatusIoTimeout,
    StatusIoHttp,
    StatusIoTooLarge,
    StatusIoCancelled,
    StatusLoading,
    StatusLoadedWithWarning,
    StatusCrossOriginRefused,
    StatusLoadNotPackage,
    StatusLoadStrictWorkbook,
    StatusCsvUnterminatedQuote,
    StatusCsvInvalidUtf8,
    StatusCsvTooManyRows,
    StatusCsvTooManyColumns,
    StatusCsvTextTooLong,
    StatusCsvTooManyCells,
    StatusCsvInputTooLarge,
    LeftOutCsvUnparsed,
    StatusLoadMacroWorkbook,
    StatusLoadBinaryWorkbook,
    DiagUrlMalformed,
    DiagUrlScheme,
    LeftOutNumberFormats,
    LeftOutCellFormatting,
    LeftOutRichText,
    LeftOutMergedCells,
    LeftOutComments,
    LeftOutDrawings,
    LeftOutChartSheets,
    LeftOutColumnWidths,
    LeftOutHidden,
    LeftOutRowHeights,
    LeftOutNamedRanges,
    LeftOutOtherSheet,
    LeftOutCalculation,
    LeftOutCurrency,
    LeftOutProtectedFormulas,
    LeftOutValuesKept,
    MenuFileLoadUrl,
    MenuFileLoadUrlDesc,
    MenuFileQuit,
    MenuFileQuitDesc,
    StatusLoadCancelled,
    StatusPushFailed,
    StatusPushing,
    StatusPushed,
    StatusPushNotConfigured,
    MenuFilePushServer,
    MenuFilePushServerDesc,
    StatusSaved,
    StatusDownloaded,
    StatusLoaded,
    StatusIoBusy,
    StatusLoadUnsupported,
    StatusLoadNotSpreadsheet,
    StatusLoadEncrypted,
    StatusLoadTooLarge,
    StatusLoadDamaged,
    DiagFileNameEmpty,
    DiagTextTooLong,
    StatusNothingToRedo,
    StatusExt,
    PromptCopySource,
    PromptCopyDest,
    PromptMoveSource,
    PromptMoveDest,
    PromptConfirmNew,
    PromptDiscardOpen,
    PromptDiscardLoadUrl,
    PromptOverwrite,
    PromptConfirmQuit,
    PromptTextSavePath,
    PromptTextOpenPath,
    PromptTextUrl,
    PromptTextSheetName,
    StatusNotAvailable,
    DiagSheetLimit,
    DiagSheetNameEmpty,
    DiagSheetNameTooLong,
    DiagSheetNameDuplicate,
    DiagSheetNameForbiddenChar,
    DiagSheetNameQuoteAtEdge,
    DiagSheetChangeRefused,
    StatusSheetSwitched,
    StatusSheetAdded,
    StatusSheetRenamed,
    ButtonOk,
    ButtonCancel,
    ButtonYes,
    ButtonNo,
    MenuFile,
    MenuFileDesc,
    MenuFileNew,
    MenuFileNewDesc,
    MenuFileOpen,
    MenuFileOpenDesc,
    MenuFileSave,
    MenuFileSaveDesc,
    MenuEdit,
    MenuEditDesc,
    MenuEditUndo,
    MenuEditUndoDesc,
    MenuEditRedo,
    MenuEditRedoDesc,
    MenuRange,
    MenuRangeDesc,
    MenuRangeErase,
    MenuRangeEraseDesc,
    MenuRangeCopy,
    MenuRangeCopyDesc,
    MenuRangeMove,
    MenuRangeMoveDesc,
    MenuWorksheet,
    MenuWorksheetDesc,
    MenuWorksheetAdd,
    MenuWorksheetAddDesc,
    MenuWorksheetRename,
    MenuWorksheetRenameDesc,
    MenuWorksheetNext,
    MenuWorksheetNextDesc,
    MenuWorksheetPrevious,
    MenuWorksheetPreviousDesc,
    MenuView,
    MenuViewDesc,
    MenuViewTheme,
    MenuViewThemeDesc,
    AnnounceCellFormula,
    AnnounceCellValue,
    AnnounceCellLabel,
    AnnounceCellEmpty,
    AnnounceMenuRoot,
    AnnounceMenuSub,
    AnnounceWithStatus,
    EnlargeWindow,
}

pub fn text(key: StringKey) -> &'static str {
    match key {
        StringKey::BadgeReady => "READY",
        StringKey::BadgeValue => "VALUE",
        StringKey::BadgeLabel => "LABEL",
        StringKey::BadgeEdit => "EDIT",
        StringKey::BadgePoint => "POINT",
        StringKey::BadgeMenu => "MENU",
        StringKey::BadgeDialog => "DIALOG",
        StringKey::DiagSyntax => {
            "Formula syntax error at character {count}; the entry was not stored"
        }
        StringKey::DiagUseQuoteForText => {
            "To store text that starts with a digit, begin it with an apostrophe (')"
        }
        StringKey::DiagInvalidRange => "Enter a valid cell or range reference (for example A1:B3)",
        StringKey::DiagMoveOutOfGrid => "Move destination extends outside the grid",
        StringKey::DiagFontMetricsMismatch => {
            "Canvas font metrics differ from theme tokens; pointer mapping adjusted"
        }
        StringKey::StatusNothingToUndo => "Nothing to undo",
        StringKey::StatusIoNotFound => "The file was not found",
        StringKey::StatusIoPermission => "Permission to access the file was denied",
        StringKey::StatusIoExists => "A file with that name already exists",
        StringKey::StatusIoInvalidPath => "That location is not a valid file path",
        StringKey::StatusIoNoSpace => "There is no free space for the file",
        StringKey::StatusIoIo => "The file could not be read or written",
        StringKey::StatusIoNetwork => "The file could not be reached over the network",
        StringKey::StatusIoTimeout => "The transfer took too long and was stopped",
        StringKey::StatusIoHttp => "The server answered with HTTP status {count}",
        StringKey::StatusIoTooLarge => "The file is larger than the 64 MiB limit",
        StringKey::StatusIoCancelled => "The transfer was cancelled",
        StringKey::StatusLoading => "Loading the file...",
        StringKey::StatusLoadedWithWarning => "Loaded {name}. Left out: {kinds}.",
        StringKey::StatusCrossOriginRefused => {
            "This site does not allow loading files from other origins"
        }
        StringKey::StatusLoadNotPackage => "{name} is not a valid spreadsheet package",
        StringKey::StatusLoadStrictWorkbook => {
            "{name} is a strict OOXML workbook, which cannot be opened"
        }
        StringKey::StatusCsvUnterminatedQuote => {
            "{name}: the quoted field that starts on line {line} is never closed"
        }
        StringKey::StatusCsvInvalidUtf8 => "{name}: line {line} is not valid UTF-8 text",
        StringKey::StatusCsvTooManyRows => {
            "{name}: line {line} is past the last row a sheet can hold"
        }
        StringKey::StatusCsvTooManyColumns => {
            "{name}: line {line} has more columns than a sheet can hold"
        }
        StringKey::StatusCsvTextTooLong => {
            "{name}: line {line} has text longer than a cell can hold"
        }
        StringKey::StatusCsvTooManyCells => {
            "{name}: line {line} goes over the number of cells a load can hold"
        }
        StringKey::StatusCsvInputTooLarge => "{name} is larger than a load can read",
        StringKey::LeftOutCsvUnparsed => "formulas that could not be read, kept as text",
        StringKey::StatusLoadMacroWorkbook => {
            "{name} is a macro-enabled workbook and cannot be opened"
        }
        StringKey::StatusLoadBinaryWorkbook => "{name} is a binary workbook and cannot be opened",
        StringKey::DiagUrlMalformed => "Enter a full address that starts with https:// or http://",
        StringKey::DiagUrlScheme => "Only http:// and https:// addresses can be loaded",
        StringKey::LeftOutNumberFormats => "number formats",
        StringKey::LeftOutCellFormatting => "cell formatting",
        StringKey::LeftOutRichText => "rich text formatting",
        StringKey::LeftOutMergedCells => "merged cells",
        StringKey::LeftOutComments => "comments",
        StringKey::LeftOutDrawings => "drawings and charts",
        StringKey::LeftOutChartSheets => "chart or dialog sheets",
        StringKey::LeftOutColumnWidths => "column widths",
        StringKey::LeftOutHidden => "hidden rows, columns, or sheets",
        StringKey::LeftOutRowHeights => "row heights",
        StringKey::LeftOutNamedRanges => "named ranges",
        StringKey::LeftOutOtherSheet => "other sheet content",
        StringKey::LeftOutCalculation => "calculation settings",
        StringKey::LeftOutCurrency => "currency codes",
        StringKey::LeftOutProtectedFormulas => "protected formulas kept as written",
        StringKey::LeftOutValuesKept => "formulas kept as their last values",
        StringKey::MenuFileLoadUrl => "Load URL",
        StringKey::MenuFileLoadUrlDesc => "Open a spreadsheet from a web address",
        StringKey::MenuFileQuit => "Quit",
        StringKey::MenuFileQuitDesc => "Quit Proto123; asks first when there are unsaved changes",
        StringKey::StatusLoadCancelled => "Loading cancelled",
        StringKey::StatusSaved => "Saved {name}",
        StringKey::StatusDownloaded => "Downloaded {name}",
        StringKey::StatusLoaded => "Loaded {name}",
        StringKey::StatusIoBusy => "Wait for the current file operation to finish",
        StringKey::StatusLoadUnsupported => "{name} is not a file type Proto123 can open",
        StringKey::StatusLoadNotSpreadsheet => "{name} is not a spreadsheet",
        StringKey::StatusLoadEncrypted => "{name} is encrypted and cannot be opened",
        StringKey::StatusLoadTooLarge => "{name} is too large to open ({detail})",
        StringKey::StatusLoadDamaged => {
            "{name} is damaged or not a valid spreadsheet file ({detail})"
        }
        StringKey::DiagFileNameEmpty => "Enter a file name",
        StringKey::StatusPushFailed => "Push to the server failed: {detail}",
        StringKey::StatusPushing => "Sending {name} to the server...",
        StringKey::StatusPushed => "Pushed {name} to the server",
        StringKey::StatusPushNotConfigured => "Push Server is not configured for this app",
        StringKey::MenuFilePushServer => "Push Server",
        StringKey::MenuFilePushServerDesc => "Send the workbook to the configured server",
        StringKey::DiagTextTooLong => {
            "Text is longer than {limit} characters; shorten it to enter it"
        }
        StringKey::StatusNothingToRedo => "Nothing to redo",
        StringKey::StatusExt => "[EXT]",
        StringKey::PromptCopySource => "Copy source range:",
        StringKey::PromptCopyDest => "Copy destination range:",
        StringKey::PromptMoveSource => "Move source range:",
        StringKey::PromptMoveDest => "Move destination range:",
        StringKey::PromptConfirmNew => "Discard current workbook and start a new one?",
        StringKey::PromptDiscardOpen => "Discard current workbook and open another file?",
        StringKey::PromptDiscardLoadUrl => "Discard current workbook and load a file from a URL?",
        StringKey::PromptOverwrite => "A file with this name exists. Overwrite it?",
        StringKey::PromptConfirmQuit => "Quit with unsaved changes?",
        StringKey::PromptTextSavePath => "Save as:",
        StringKey::PromptTextOpenPath => "Open:",
        StringKey::PromptTextUrl => "URL:",
        StringKey::PromptTextSheetName => "Sheet name:",
        StringKey::StatusNotAvailable => "This action is not available yet.",
        StringKey::ButtonOk => "OK",
        StringKey::ButtonCancel => "Cancel",
        StringKey::ButtonYes => "Yes",
        StringKey::ButtonNo => "No",
        StringKey::MenuFile => "File",
        StringKey::MenuFileDesc => "Workbook commands",
        StringKey::MenuFileNew => "New",
        StringKey::MenuFileNewDesc => "Start a new empty workbook",
        StringKey::MenuFileOpen => "Open",
        StringKey::MenuFileOpenDesc => "Open a spreadsheet file",
        StringKey::MenuFileSave => "Save",
        StringKey::MenuFileSaveDesc => "Save the workbook as an .ods file",
        StringKey::MenuEdit => "Edit",
        StringKey::MenuEditDesc => "Undo and redo changes",
        StringKey::MenuEditUndo => "Undo",
        StringKey::MenuEditUndoDesc => "Undo the last change",
        StringKey::MenuEditRedo => "Redo",
        StringKey::MenuEditRedoDesc => "Redo the last undone change",
        StringKey::MenuRange => "Range",
        StringKey::MenuRangeDesc => "Erase, copy, or move cells",
        StringKey::MenuRangeErase => "Erase",
        StringKey::MenuRangeEraseDesc => "Clear the selected cells",
        StringKey::MenuRangeCopy => "Copy",
        StringKey::MenuRangeCopyDesc => "Copy a range to another place",
        StringKey::MenuRangeMove => "Move",
        StringKey::MenuRangeMoveDesc => "Move a range to another place",
        StringKey::DiagSheetLimit => "A workbook holds at most {limit} sheets",
        StringKey::DiagSheetNameEmpty => "Enter a sheet name",
        StringKey::DiagSheetNameTooLong => "A sheet name is at most {limit} characters",
        StringKey::DiagSheetNameDuplicate => "Another sheet already has that name",
        StringKey::DiagSheetNameForbiddenChar => "A sheet name cannot contain {detail}",
        StringKey::DiagSheetNameQuoteAtEdge => {
            "A sheet name cannot start or end with an apostrophe"
        }
        StringKey::DiagSheetChangeRefused => "The sheet change was refused",
        StringKey::StatusSheetSwitched => "{sheet}, sheet {count} of {total}",
        StringKey::StatusSheetAdded => "Added {sheet}, sheet {count} of {total}",
        StringKey::StatusSheetRenamed => "Renamed the sheet to {sheet}",
        StringKey::MenuWorksheet => "Worksheet",
        StringKey::MenuWorksheetDesc => "Add, rename, and switch sheets",
        StringKey::MenuWorksheetAdd => "Add",
        StringKey::MenuWorksheetAddDesc => "Add an empty sheet after the last one",
        StringKey::MenuWorksheetRename => "Rename",
        StringKey::MenuWorksheetRenameDesc => "Rename the active sheet",
        StringKey::MenuWorksheetNext => "Next",
        StringKey::MenuWorksheetNextDesc => "Switch to the next sheet",
        StringKey::MenuWorksheetPrevious => "Previous",
        StringKey::MenuWorksheetPreviousDesc => "Switch to the previous sheet",
        StringKey::MenuView => "View",
        StringKey::MenuViewDesc => "Display and theme settings",
        StringKey::MenuViewTheme => "Theme",
        StringKey::MenuViewThemeDesc => "Cycle through built-in color themes",
        StringKey::AnnounceCellFormula => "{addr}, formula {formula}, value {value}, {mode}",
        StringKey::AnnounceCellValue => "{addr}, value {value}, {mode}",
        StringKey::AnnounceCellLabel => "{addr}, label {label}, {mode}",
        StringKey::AnnounceCellEmpty => "{addr}, empty, {mode}",
        StringKey::AnnounceMenuRoot => "Menu {item}: {desc}, {mode}",
        StringKey::AnnounceMenuSub => "Menu {parent}, {item}: {desc}, {mode}",
        StringKey::AnnounceWithStatus => "{base}, {status}",
        StringKey::EnlargeWindow => "Enlarge the window to at least {cols}x{rows}",
    }
}
