//! File commands and host I/O results (Spec 002 T058, T084, T087; contracts/commands.md "Files"
//! and "I/O results", data-model "Save (native)", "Load", and "Unsaved flag", host-io §5).

use crate::command::PromptButton;
use crate::document::{Document, Source, SourceFormat};
use crate::files::{self, Decoded, FileError, Kind, base_name, document_name};
use crate::io::{FetchMode, Intent, Pending, PendingKind, StartupConfig};
use crate::prompt::{ConfirmKind, Continuation, Prompt, TextKind};
use crate::session::{HostKind, Mode, Session, Status, StatusArgs, StatusKind};
use crate::strings::StringKey;
use crate::url::{Url, UrlError};
use proto123_csv::{CsvError, CsvErrorKind};
use proto123_package::{LeftOut, LoadReport};
use proto123_xlsx::{XlsxError, XlsxKind};

impl Session {
    /// `file.save`: asks for a name, prefilled with the proposed `.ods` name (FR-017).
    pub(crate) fn file_save(&mut self) {
        if self.refuse_while_io_pending() {
            return;
        }
        let proposed = self.document().proposed_ods_name();
        self.open_text_prompt(TextKind::SavePath, proposed);
    }

    /// `file.open`: asks first when there is unsaved work (FR-015), then starts the open.
    pub(crate) fn file_open(&mut self) {
        if self.refuse_while_io_pending() {
            return;
        }
        if self.document().unsaved {
            self.set_prompt(Some(Prompt::Confirm {
                kind: ConfirmKind::Discard(Continuation::Open),
                focus: PromptButton::No,
            }));
            self.set_mode(Mode::Dialog);
            return;
        }
        self.start_open();
    }

    /// Starts an open once the workbook may be replaced: the browser picker on web, the path
    /// prompt on native.
    pub(crate) fn start_open(&mut self) {
        match self.host_kind() {
            HostKind::Web => {
                self.close_prompt();
                let token = self.start_pick();
                self.queue(Intent::PickFile { token });
            }
            HostKind::Native => self.open_text_prompt(TextKind::OpenPath, String::new()),
        }
    }

    /// A text prompt was submitted with `text`.
    pub(crate) fn submit_text(&mut self, kind: TextKind, text: &str) -> bool {
        match kind {
            TextKind::SavePath => self.submit_save(text),
            TextKind::OpenPath => self.submit_open(text),
            TextKind::SheetName(id) => self.submit_sheet_name(id, text),
            TextKind::Url => self.submit_url(text),
        }
    }

    /// The overwrite question was answered Yes.
    pub(crate) fn overwrite_confirmed(&mut self, path: String) {
        self.close_prompt();
        self.write_file(path, true);
    }

    /// An `exists` failure on a write that did not allow overwriting: the path to ask about, once
    /// the pending write is cleared.
    pub(crate) fn take_write_target(&mut self, token: u64) -> Option<String> {
        match self.pending().cloned() {
            Some(Pending {
                token: pending,
                kind:
                    PendingKind::WriteFile {
                        path,
                        overwrite: false,
                        ..
                    },
            }) if pending == token => {
                self.take_pending(token);
                Some(path)
            }
            _ => None,
        }
    }

    pub(crate) fn ask_overwrite(&mut self, path: String) {
        self.set_prompt(Some(Prompt::Confirm {
            kind: ConfirmKind::Overwrite { path },
            focus: PromptButton::No,
        }));
        self.set_mode(Mode::Dialog);
    }

    /// `io.loaded`: replaces the workbook when the token is the pending read or the last pick.
    pub(crate) fn io_loaded(
        &mut self,
        token: u64,
        name: String,
        bytes: Vec<u8>,
        resolved: Option<String>,
    ) {
        let fetched = match self.pending() {
            Some(Pending {
                token: pending,
                kind: PendingKind::Fetch { url, .. },
            }) if *pending == token => Some(url.clone()),
            _ => None,
        };
        if let Some(url) = fetched {
            // The URL names the file: its last segment is the name, and the bytes decide the format.
            self.take_pending(token);
            self.load_fetched(&url, bytes);
            return;
        }
        let read_pending = matches!(
            self.pending(),
            Some(Pending { token: pending, kind: PendingKind::ReadFile }) if *pending == token
        );
        if read_pending {
            self.take_pending(token);
        } else if self.last_pick_token == Some(token) {
            self.last_pick_token = None;
        } else {
            // A result for a token nothing waits for (a cancelled fetch, say) changes nothing.
            self.io_succeeded(token);
            return;
        }
        let source = match resolved {
            Some(path) => Source::Path(path),
            None => Source::Picked(base_name(&name).to_owned()),
        };
        match files::decode(&name, &bytes) {
            Ok(decoded) => self.load_document(decoded, &name, source),
            Err(error) => self.set_status(load_error_status(&name, &error)),
        }
    }

    /// Loads the bytes of a fetched URL (research R9, contracts/host-io.md §3).
    fn load_fetched(&mut self, url: &str, bytes: Vec<u8>) {
        let Ok(address) = Url::parse(url) else {
            self.set_status(url_status(UrlError::Malformed));
            return;
        };
        let file = address.file_name();
        match files::decode(&file, &bytes) {
            Ok(decoded) => self.load_document(decoded, &file, Source::Url(url.to_owned())),
            Err(error) => self.set_status(load_error_status(&file, &error)),
        }
    }

    /// `io.written`: the file at `resolved_path` holds the bytes captured at the pending write.
    pub(crate) fn io_written(&mut self, token: u64, resolved_path: String) {
        let captured = match self.pending() {
            Some(Pending {
                token: pending,
                kind: PendingKind::WriteFile { revision, .. },
            }) if *pending == token => *revision,
            _ => return,
        };
        self.take_pending(token);
        let name = document_name(&resolved_path);
        let unsaved = self.document().revision != captured;
        self.doc.source = Source::Path(resolved_path.clone());
        self.doc.name = name.clone();
        self.doc.format = SourceFormat::Ods;
        self.set_unsaved(unsaved);
        self.set_status(named_status(
            StringKey::StatusSaved,
            &name,
            StatusKind::Info,
        ));
    }

    /// Whether a mutating command must wait for a pending read or fetch (FR-039). Writes do not
    /// block editing: their bytes were captured already.
    pub(crate) fn blocks_mutation(&mut self) -> bool {
        let loading = matches!(
            self.pending().map(|p| &p.kind),
            Some(PendingKind::ReadFile | PendingKind::Fetch { .. })
        );
        if loading {
            self.set_status(busy_status());
        }
        loading
    }

    /// Refuses a file command while any I/O is pending (contracts/host-io.md §5).
    fn refuse_while_io_pending(&mut self) -> bool {
        if self.pending().is_some() {
            self.set_status(busy_status());
            return true;
        }
        false
    }

    pub(crate) fn close_prompt(&mut self) {
        self.set_prompt(None);
        self.set_mode(Mode::Ready);
    }

    fn submit_save(&mut self, typed: &str) -> bool {
        let Some(file) = saved_file_name(typed) else {
            return self.empty_file_name();
        };
        self.close_prompt();
        match self.host_kind() {
            HostKind::Native => self.write_file(file, false),
            HostKind::Web => self.download(file),
        }
        false
    }

    fn submit_open(&mut self, typed: &str) -> bool {
        let path = typed.trim();
        if path.is_empty() {
            return self.empty_file_name();
        }
        let path = path.to_owned();
        self.close_prompt();
        match self.start_pending(PendingKind::ReadFile) {
            Ok(token) => self.queue(Intent::ReadFile { token, path }),
            Err(_) => self.set_status(busy_status()),
        }
        false
    }

    /// Queues a native write of the current document, capturing its revision (FR-015).
    fn write_file(&mut self, path: String, overwrite: bool) {
        if self.pending().is_some() {
            self.set_status(busy_status());
            return;
        }
        let source = match &self.document().source {
            Source::Path(current) => Some(current.clone()),
            _ => None,
        };
        let revision = self.document().revision;
        let kind = PendingKind::WriteFile {
            path: path.clone(),
            overwrite,
            revision,
        };
        match self.start_pending(kind) {
            Ok(token) => self.queue(Intent::WriteFile {
                token,
                path,
                overwrite,
                source,
            }),
            Err(_) => self.set_status(busy_status()),
        }
    }

    /// A web save: the browser takes the bytes, which counts as success (host-io §2, FR-015).
    fn download(&mut self, file: String) {
        self.set_unsaved(false);
        self.doc.name = document_name(&file);
        self.set_status(named_status(
            StringKey::StatusDownloaded,
            &file,
            StatusKind::Info,
        ));
        self.queue(Intent::Download { name: file });
    }

    /// Replaces the workbook with a loaded file: a new saved document at A1 of sheet 1 with
    /// empty undo history (FR-020).
    fn load_document(&mut self, decoded: Decoded, file: &str, source: Source) {
        let name = document_name(file);
        let Decoded {
            workbook,
            report,
            format,
        } = decoded;
        let kinds = left_out_kinds(&report);
        self.replace_workbook(
            workbook,
            Document {
                name: name.clone(),
                source,
                format,
                unsaved: false,
                revision: 0,
            },
        );
        let status = if kinds.is_empty() {
            named_status(StringKey::StatusLoaded, &name, StatusKind::Info)
        } else {
            Status {
                key: StringKey::StatusLoadedWithWarning,
                args: StatusArgs {
                    name: Some(name),
                    kinds,
                    ..StatusArgs::default()
                },
                hint: None,
                kind: StatusKind::Info,
            }
        };
        self.set_status(status);
    }

    /// `file.loadUrl`: asks for an address, after the discard question when there is unsaved work.
    pub(crate) fn file_load_url(&mut self) {
        if self.refuse_while_io_pending() {
            return;
        }
        if self.document().unsaved {
            self.set_prompt(Some(Prompt::Confirm {
                kind: ConfirmKind::Discard(Continuation::LoadUrl),
                focus: PromptButton::No,
            }));
            self.set_mode(Mode::Dialog);
            return;
        }
        self.start_load_url();
    }

    /// Opens the address prompt. Native starts with `https://`; the page's own origin is the
    /// default on web, so the field starts empty there (contracts/commands.md).
    pub(crate) fn start_load_url(&mut self) {
        let initial = match self.host_kind() {
            HostKind::Native => "https://".to_owned(),
            HostKind::Web => String::new(),
        };
        self.open_text_prompt(TextKind::Url, initial);
    }

    /// Checks an address and, when the policy allows it, queues the fetch (R9, host-io §5).
    /// Diagnostics keep the prompt open so the address can be corrected.
    fn submit_url(&mut self, typed: &str) -> bool {
        let typed = typed.trim();
        if typed.is_empty() {
            self.set_status(url_status(UrlError::Malformed));
            return false;
        }
        let target = match self.resolve_address(typed) {
            Ok(url) => url,
            Err(error) => {
                self.set_status(url_status(error));
                return false;
            }
        };
        self.close_prompt();
        self.queue_fetch(target);
        false
    }

    /// An address as this host reads it: on web, relative addresses resolve against the page.
    fn resolve_address(&self, typed: &str) -> Result<Url, UrlError> {
        match (self.host_kind(), &self.page) {
            (HostKind::Web, Some(page)) => page.resolve(typed),
            _ => Url::parse(typed),
        }
    }

    /// Queues a fetch of `target` when the host's policy allows it (FR-036, host-io §5). A refused
    /// address or a busy session shows its status, and nothing is queued.
    fn queue_fetch(&mut self, target: Url) {
        let mode = match (self.host_kind(), &self.page) {
            (HostKind::Native, _) => FetchMode::Cors,
            (HostKind::Web, Some(page)) if target.same_origin(page) => FetchMode::SameOrigin,
            (HostKind::Web, _) if self.allow_cross_origin => FetchMode::Cors,
            (HostKind::Web, _) => {
                self.set_status(Status {
                    key: StringKey::StatusCrossOriginRefused,
                    args: StatusArgs::default(),
                    hint: None,
                    kind: StatusKind::Error,
                });
                return;
            }
        };
        let url = target.without_fragment();
        let kind = PendingKind::Fetch {
            cancellable: true,
            url: url.clone(),
        };
        match self.start_pending(kind) {
            Ok(token) => {
                self.set_status(Status {
                    key: StringKey::StatusLoading,
                    args: StatusArgs::default(),
                    hint: None,
                    kind: StatusKind::Info,
                });
                self.queue(Intent::Fetch { token, url, mode });
            }
            Err(_) => self.set_status(busy_status()),
        }
    }

    /// Startup loading (FR-037, host-io §5). Web loads `?file=` from the page address, else the
    /// host page's default; native loads its command-line argument, a path or an `http(s)` address.
    /// A failed startup load reports its reason and leaves the empty workbook as it is.
    pub fn start(&mut self, config: StartupConfig) {
        self.push_configured = config.push_configured;
        self.set_web_page(config.page_url.as_deref(), config.allow_cross_origin);
        match self.host_kind() {
            HostKind::Web => {
                let named = |text: Option<String>| {
                    text.map(|text| text.trim().to_owned())
                        .filter(|text| !text.is_empty())
                };
                let from_page = named(self.page.as_ref().and_then(|page| page.query_param("file")));
                let file = from_page.or_else(|| named(config.initial_file));
                if let Some(file) = file {
                    self.start_web_file(&file);
                }
            }
            HostKind::Native => {
                if let Some(source) = config.startup_source {
                    self.start_native_source(&source);
                }
            }
        }
    }

    fn start_web_file(&mut self, file: &str) {
        match self.resolve_address(file) {
            Ok(url) => self.queue_fetch(url),
            Err(error) => self.set_status(url_status(error)),
        }
    }

    fn start_native_source(&mut self, source: &str) {
        if !is_http_address(source) {
            match self.start_pending(PendingKind::ReadFile) {
                Ok(token) => self.queue(Intent::ReadFile {
                    token,
                    path: source.to_owned(),
                }),
                Err(_) => self.set_status(busy_status()),
            }
            return;
        }
        match Url::parse(source) {
            Ok(url) => self.queue_fetch(url),
            Err(error) => self.set_status(url_status(error)),
        }
    }

    /// `file.pushServer`: sends the current `.ods` bytes to the configured destination (FR-038).
    /// The bytes are built when the queue drains; the revision recorded here decides later whether
    /// the workbook is still unsaved (FR-015).
    pub(crate) fn file_push_server(&mut self) {
        if !self.push_configured {
            self.set_status(Status {
                key: StringKey::StatusPushNotConfigured,
                args: StatusArgs::default(),
                hint: None,
                kind: StatusKind::Error,
            });
            return;
        }
        if self.refuse_while_io_pending() {
            return;
        }
        let name = self.document().proposed_ods_name();
        let revision = self.document().revision;
        let kind = PendingKind::Push {
            name: name.clone(),
            revision,
        };
        match self.start_pending(kind) {
            Ok(token) => {
                self.set_status(named_status(
                    StringKey::StatusPushing,
                    &name,
                    StatusKind::Info,
                ));
                self.queue(Intent::Push { token, name });
            }
            Err(_) => self.set_status(busy_status()),
        }
    }

    /// `app.quit` (native only): refused while a save is being written, asks first when there
    /// are unsaved changes, and otherwise leaves the host's loop (FR-061, host-io §5).
    pub(crate) fn app_quit(&mut self) {
        if self.host_kind() == HostKind::Web {
            self.action_not_available();
            return;
        }
        if matches!(
            self.pending().map(|p| &p.kind),
            Some(PendingKind::Push { .. })
        ) {
            self.set_status(busy_status());
            return;
        }
        if self.document().unsaved {
            self.set_prompt(Some(Prompt::Confirm {
                kind: ConfirmKind::Quit,
                focus: PromptButton::No,
            }));
            self.set_mode(Mode::Dialog);
            return;
        }
        self.queue(Intent::Quit);
    }

    /// The web page's address and the site's cross-origin policy (FR-036, research R9). Called by
    /// the web host before the first command; without a page, every fetch is cross-origin.
    pub fn set_web_page(&mut self, page_url: Option<&str>, allow_cross_origin: bool) {
        self.page = page_url.and_then(|text| Url::parse(text).ok());
        self.allow_cross_origin = allow_cross_origin;
    }

    /// Shows the empty-name diagnostic and keeps the prompt open (FR-017).
    fn empty_file_name(&mut self) -> bool {
        self.set_status(Status {
            key: StringKey::DiagFileNameEmpty,
            args: StatusArgs::default(),
            hint: None,
            kind: StatusKind::Error,
        });
        false
    }
}

/// The save name the user typed, with `.ods` appended unless it already ends in `.ods` in any
/// case (FR-017). `None` when nothing but spaces was typed.
fn saved_file_name(typed: &str) -> Option<String> {
    let name = typed.trim();
    if name.is_empty() {
        return None;
    }
    if name.to_ascii_lowercase().ends_with(".ods") {
        Some(name.to_owned())
    } else {
        Some(format!("{name}.ods"))
    }
}

/// Whether a native startup argument names a web address rather than a path.
fn is_http_address(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

fn busy_status() -> Status {
    Status {
        key: StringKey::StatusIoBusy,
        args: StatusArgs::default(),
        hint: None,
        kind: StatusKind::Error,
    }
}

fn named_status(key: StringKey, name: &str, kind: StatusKind) -> Status {
    Status {
        key,
        args: StatusArgs {
            name: Some(name.to_owned()),
            ..StatusArgs::default()
        },
        hint: None,
        kind,
    }
}

/// The status for a file that could not be loaded. Keys group the causes the user can act on;
/// the detail names the exact rule (ods-mapping §4).
fn load_error_status(name: &str, error: &FileError) -> Status {
    use proto123_ods::OdsError;
    use proto123_package::{LimitKind, PackageError};
    let key = match error {
        FileError::Unsupported(kind) => match kind {
            Kind::MacroXlsx => StringKey::StatusLoadMacroWorkbook,
            Kind::BinaryXlsx | Kind::LegacyBinary => StringKey::StatusLoadBinaryWorkbook,
            Kind::Encrypted => StringKey::StatusLoadEncrypted,
            Kind::NotPackage => StringKey::StatusLoadNotPackage,
            // `files::decode` reads these kinds, so they never reach this status.
            Kind::Xlsx | Kind::Csv | Kind::Tsv | Kind::OtherZip | Kind::Ods => {
                StringKey::StatusLoadUnsupported
            }
        },
        FileError::Csv(csv) => return csv_error_status(name, csv),
        FileError::Xlsx(xlsx) => return xlsx_error_status(name, xlsx),
        FileError::Ods(OdsError::NotSpreadsheet { .. }) => StringKey::StatusLoadNotSpreadsheet,
        FileError::Ods(OdsError::EncryptedPackage | OdsError::Package(PackageError::Encrypted)) => {
            StringKey::StatusLoadEncrypted
        }
        FileError::Ods(OdsError::Package(PackageError::Limit(
            LimitKind::InputSize | LimitKind::Decompressed | LimitKind::Cells | LimitKind::Sheets,
        ))) => StringKey::StatusLoadTooLarge,
        FileError::Ods(_) => StringKey::StatusLoadDamaged,
    };
    Status {
        key,
        args: StatusArgs {
            name: Some(name.to_owned()),
            ..StatusArgs::with_detail(&format!("{error:?}"))
        },
        hint: None,
        kind: StatusKind::Error,
    }
}

/// The status for an `.xlsx` workbook that cannot be read (FR-055 to FR-058). The detail names
/// the typed cause, as the `.ods` status does.
fn xlsx_error_status(name: &str, error: &XlsxError) -> Status {
    use proto123_package::{LimitKind, PackageError};
    let key = match error {
        XlsxError::Unsupported(kind) => match kind {
            XlsxKind::Strict => StringKey::StatusLoadStrictWorkbook,
            XlsxKind::MacroEnabled => StringKey::StatusLoadMacroWorkbook,
            XlsxKind::Binary | XlsxKind::LegacyBinary => StringKey::StatusLoadBinaryWorkbook,
            XlsxKind::Encrypted => StringKey::StatusLoadEncrypted,
        },
        XlsxError::Package(PackageError::Encrypted) => StringKey::StatusLoadEncrypted,
        XlsxError::Package(PackageError::Limit(
            LimitKind::InputSize
            | LimitKind::Decompressed
            | LimitKind::Cells
            | LimitKind::Sheets
            | LimitKind::TextLength,
        )) => StringKey::StatusLoadTooLarge,
        _ => StringKey::StatusLoadDamaged,
    };
    Status {
        key,
        args: StatusArgs {
            name: Some(name.to_owned()),
            ..StatusArgs::with_detail(&format!("{error:?}"))
        },
        hint: None,
        kind: StatusKind::Error,
    }
}

/// The status for a CSV or TSV file rejected at a line (FR-063, US6 scenario 6).
fn csv_error_status(name: &str, error: &CsvError) -> Status {
    let key = match error.kind {
        CsvErrorKind::UnterminatedQuote => StringKey::StatusCsvUnterminatedQuote,
        CsvErrorKind::InvalidUtf8 => StringKey::StatusCsvInvalidUtf8,
        CsvErrorKind::TooManyRows => StringKey::StatusCsvTooManyRows,
        CsvErrorKind::TooManyColumns => StringKey::StatusCsvTooManyColumns,
        CsvErrorKind::TextTooLong => StringKey::StatusCsvTextTooLong,
        CsvErrorKind::TooManyCells => StringKey::StatusCsvTooManyCells,
        CsvErrorKind::InputTooLarge => StringKey::StatusCsvInputTooLarge,
    };
    Status {
        key,
        args: StatusArgs {
            name: Some(name.to_owned()),
            line: Some(usize::try_from(error.line).unwrap_or(usize::MAX)),
            ..StatusArgs::default()
        },
        hint: None,
        kind: StatusKind::Error,
    }
}

/// The warning kinds of a load, in the fixed order of the report (research R19, R25).
fn left_out_kinds(report: &LoadReport) -> Vec<StringKey> {
    let mut kinds: Vec<StringKey> = report
        .left_out
        .iter()
        .map(|kind| left_out_key(*kind))
        .collect();
    if report.protected_formulas > 0 {
        kinds.push(StringKey::LeftOutProtectedFormulas);
    }
    if report.formulas_as_values > 0 {
        kinds.push(StringKey::LeftOutValuesKept);
    }
    if report.unparsed_csv_formulas > 0 {
        kinds.push(StringKey::LeftOutCsvUnparsed);
    }
    kinds
}

/// The catalog label of a left-out kind, as the load warning shows it.
pub fn left_out_label(kind: LeftOut) -> &'static str {
    crate::strings::text(left_out_key(kind))
}

fn left_out_key(kind: LeftOut) -> StringKey {
    match kind {
        LeftOut::NumberFormats => StringKey::LeftOutNumberFormats,
        LeftOut::CellFormatting => StringKey::LeftOutCellFormatting,
        LeftOut::RichTextFormatting => StringKey::LeftOutRichText,
        LeftOut::MergedCells => StringKey::LeftOutMergedCells,
        LeftOut::Comments => StringKey::LeftOutComments,
        LeftOut::DrawingsAndCharts => StringKey::LeftOutDrawings,
        LeftOut::ChartOrDialogSheets => StringKey::LeftOutChartSheets,
        LeftOut::ColumnWidths => StringKey::LeftOutColumnWidths,
        LeftOut::HiddenContent => StringKey::LeftOutHidden,
        LeftOut::RowHeights => StringKey::LeftOutRowHeights,
        LeftOut::NamedRanges => StringKey::LeftOutNamedRanges,
        LeftOut::OtherSheetContent => StringKey::LeftOutOtherSheet,
        LeftOut::CalculationSettings => StringKey::LeftOutCalculation,
        LeftOut::CurrencyCode => StringKey::LeftOutCurrency,
    }
}

/// The status for an address the core refuses (`diag.url.*`).
fn url_status(error: UrlError) -> Status {
    let key = match error {
        UrlError::Malformed => StringKey::DiagUrlMalformed,
        UrlError::Scheme => StringKey::DiagUrlScheme,
    };
    Status {
        key,
        args: StatusArgs::default(),
        hint: None,
        kind: StatusKind::Error,
    }
}
