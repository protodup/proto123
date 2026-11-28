//! Hostile-input sweep (SC-005, AGENTS rule 30). Ignored by default; run with
//! `cargo test -p proto123-engine --test panic_hunt -- --ignored`.
//! Every input is driven through `InputMapper` and `Session::dispatch`; the test fails only
//! by panicking, and each run is bounded in steps.

#[cfg(test)]
mod hunt {
    use proto123_coord::{CellAddr, MAX_COL, MAX_ROW, SheetId};
    use proto123_engine::files::encode;
    use proto123_engine::{
        CaretKey, Command, CommandId, Effect, HomeKind, HostKind, IoError, PromptButton, REGISTRY,
        Session, SheetHit, StatusKind, TextKind, Then, UtcMillis,
    };
    use proto123_package::{Budget, Package, PackageWriter, ReadLimits};
    use proto123_theme::{GlyphSet, GridMetrics, ThemeId, high_contrast};
    use proto123_tui::{Button, InputMapper, Key, LayoutMap, Mods, Pos, RawEvent, RawKind, render};
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use std::collections::HashSet;

    /// Small deterministic generator, so a failing seed reproduces exactly.
    struct Lcg(u64);

    impl Lcg {
        fn next(&mut self) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            self.0 >> 33
        }

        fn pick<T: Copy>(&mut self, items: &[T]) -> T {
            let idx = usize::try_from(self.next()).unwrap_or(0) % items.len();
            items[idx]
        }
    }

    const CHARS: &[char] = &[
        '1',
        'a',
        'Z',
        '=',
        '(',
        ')',
        '#',
        '\'',
        '"',
        '^',
        ' ',
        '+',
        '-',
        '/',
        '*',
        '.',
        ',',
        ';',
        ':',
        '$',
        '@',
        'é',
        '\u{0}',
        '\u{1F600}',
        'E',
        'F',
        'R',
        'V',
        'C',
        'M',
        'N',
        'U',
        'T',
        'Y',
        'Z',
    ];
    const NAMED: &[Key] = &[
        Key::Enter,
        Key::Esc,
        Key::Tab,
        Key::BackTab,
        Key::Backspace,
        Key::Delete,
        Key::Left,
        Key::Right,
        Key::Up,
        Key::Down,
        Key::Home,
        Key::End,
        Key::PageUp,
        Key::PageDown,
        Key::F(2),
        Key::F(8),
        Key::Other,
    ];
    const SIZES: &[(u16, u16)] = &[
        (80, 24),
        (79, 24),
        (10, 3),
        (0, 0),
        (120, 40),
        (300, 100),
        (u16::MAX, u16::MAX),
    ];

    fn random_mods(rng: &mut Lcg) -> Mods {
        Mods {
            shift: rng.next().is_multiple_of(2),
            ctrl: rng.next().is_multiple_of(4),
            alt: rng.next().is_multiple_of(5),
            meta: false,
        }
    }

    fn random_event(rng: &mut Lcg, t_ms: u64) -> RawEvent {
        let kind = match rng.next() % 7 {
            0 => {
                let c = rng.pick(CHARS);
                RawKind::Key {
                    key: Key::Char(c),
                    mods: random_mods(rng),
                }
            }
            1 => {
                let key = rng.pick(NAMED);
                RawKind::Key {
                    key,
                    mods: random_mods(rng),
                }
            }
            2 => {
                let (cols, rows) = rng.pick(SIZES);
                RawKind::Resize { cols, rows }
            }
            3 => {
                let col = u16::try_from(rng.next() % 90).unwrap_or(0);
                let row = u16::try_from(rng.next() % 30).unwrap_or(0);
                RawKind::PointerDown {
                    at: Pos::Cell { col, row },
                    button: rng.pick(&[Button::Left, Button::Middle, Button::Right]),
                    mods: random_mods(rng),
                }
            }
            4 => {
                let col = u16::try_from(rng.next() % 90).unwrap_or(0);
                let row = u16::try_from(rng.next() % 30).unwrap_or(0);
                RawKind::PointerMove {
                    at: Pos::Cell { col, row },
                    buttons_down: rng.next().is_multiple_of(2),
                    mods: random_mods(rng),
                }
            }
            5 => {
                let col = u16::try_from(rng.next() % 90).unwrap_or(0);
                let row = u16::try_from(rng.next() % 30).unwrap_or(0);
                RawKind::PointerUp {
                    at: Pos::Cell { col, row },
                    button: Button::Left,
                    mods: random_mods(rng),
                }
            }
            _ => match rng.next() % 2 {
                0 => RawKind::Wheel {
                    dx: if rng.next().is_multiple_of(3) { 1 } else { 0 },
                    dy: if rng.next().is_multiple_of(2) { 1 } else { -1 },
                    mods: random_mods(rng),
                },
                _ => RawKind::PointerLeave,
            },
        };
        RawEvent { t_ms, kind }
    }

    /// Runs `steps` random key/pointer/menu/prompt/resize events, checking no panic occurs.
    fn sweep(seed: u64, steps: usize) {
        let mut rng = Lcg(seed);
        let mut session = Session::new(high_contrast(), HostKind::Native);
        let mut mapper = InputMapper::new(GridMetrics::DEFAULT);
        let mut area = Rect::new(0, 0, 80, 24);
        let mut layout = LayoutMap::default();
        for step in 0..steps {
            let event = random_event(&mut rng, step as u64 * 17);
            if let RawKind::Resize { cols, rows } = event.kind {
                area = Rect::new(0, 0, cols.min(120), rows.min(40));
            }
            for command in mapper.map(event, &layout, &session) {
                session.dispatch(command);
            }
            let mut buf = Buffer::empty(area);
            layout = render(&session, area, &mut buf);
        }
    }

    /// Typed hostile texts: deep nesting, very long formulas, and grid-edge references.
    fn typed(texts: &[String]) {
        let mut session = Session::new(high_contrast(), HostKind::Native);
        let mut mapper = InputMapper::new(GridMetrics::DEFAULT);
        let area = Rect::new(0, 0, 80, 24);
        let mut layout = LayoutMap::default();
        let mut t = 0;
        let mut feed = |session: &mut Session, layout: &mut LayoutMap, kind: RawKind| {
            t += 1;
            for command in mapper.map(RawEvent { t_ms: t, kind }, layout, session) {
                session.dispatch(command);
            }
            let mut buf = Buffer::empty(area);
            *layout = render(session, area, &mut buf);
        };
        feed(
            &mut session,
            &mut layout,
            RawKind::Resize { cols: 80, rows: 24 },
        );
        for text in texts {
            for c in text.chars() {
                feed(
                    &mut session,
                    &mut layout,
                    RawKind::Key {
                        key: Key::Char(c),
                        mods: Mods::default(),
                    },
                );
            }
            feed(
                &mut session,
                &mut layout,
                RawKind::Key {
                    key: Key::Enter,
                    mods: Mods::default(),
                },
            );
        }
    }

    #[test]
    #[ignore = "hostile-input sweep; run with --ignored"]
    fn random_key_pointer_menu_and_resize_sequences_never_panic() {
        for seed in 1..=4u64 {
            sweep(seed, 2_000);
        }
    }

    #[test]
    #[ignore = "hostile-input sweep; run with --ignored"]
    fn deep_nesting_and_long_formulas_never_panic() {
        let deep = format!("={}1{}", "(".repeat(300), ")".repeat(300));
        let long = format!("={}", "1+".repeat(4_000));
        let runaway = "=".to_owned() + &"-".repeat(10_000) + "1";
        let cycles = (0..20).map(|i| format!("=A{}", i + 2)).collect::<Vec<_>>();
        typed(&[deep, long, runaway]);
        typed(&cycles);
    }

    #[test]
    #[ignore = "hostile-input sweep; run with --ignored"]
    fn grid_limit_and_all_registered_commands_never_panic() {
        let mut s = Session::new(high_contrast(), HostKind::Native);
        let far = CellAddr::new(MAX_COL, MAX_ROW).unwrap_or(CellAddr::ORIGIN);
        let commands = [
            Command::NavSelectCell(far),
            Command::NavMoveRelative { dcol: 1, drow: 1 },
            Command::NavMoveRelative {
                dcol: i64::MAX,
                drow: i64::MIN,
            },
            Command::NavExtendSelection(CellAddr::ORIGIN),
            Command::NavToggleExtendMode,
            Command::NavPageScroll {
                horizontal: true,
                dir: i64::MAX,
            },
            Command::NavPageScroll {
                horizontal: false,
                dir: i64::MIN,
            },
            Command::NavJumpHome(HomeKind::RowStart),
            Command::ViewScroll {
                dcol: i64::MAX,
                drow: i64::MAX,
            },
            Command::SessionResize {
                cols: u32::MAX,
                rows: u32::MAX,
            },
            Command::SessionResizeWithMetrics {
                cols: 8,
                rows: 20,
                metrics_mismatch: true,
            },
            Command::SessionSetTheme {
                id: ThemeId::Console16,
                glyphs: Some(GlyphSet::Ascii),
            },
            Command::CellBeginEntry('='),
            Command::CellEditInput('('),
            Command::PointSetReference {
                anchor: None,
                cursor: far,
            },
            Command::CellEditCaret(CaretKey::Delete),
            Command::CellCommitEdit(Then::Move {
                dcol: i64::MAX,
                drow: i64::MAX,
            }),
            Command::CellBeginEdit,
            Command::CellBeginEditAt {
                addr: Some(CellAddr::ORIGIN),
                caret: Some(999),
            },
            Command::CellCancelEdit,
            Command::RangeErase,
            Command::RangeCopy,
            Command::PromptInput('A'),
            Command::PromptCaret(CaretKey::Backspace),
            Command::PromptFocus(PromptButton::Ok),
            Command::PromptSubmit,
            Command::PromptCancel,
            Command::RangeMove,
            Command::PromptCancel,
            Command::EditUndo,
            Command::EditRedo,
            Command::FileNewWorkbook,
            Command::PromptCancel,
            Command::ViewCycleTheme,
            Command::MenuOpen,
            Command::MenuOpenAt(2),
            Command::MenuMove(1),
            Command::MenuHover(Some(1)),
            Command::MenuActivate(Some(0)),
            Command::MenuOpen,
            Command::MenuTrigger('V'),
            Command::MenuBack,
            Command::MenuClose,
            Command::PromptCaretAt(usize::MAX),
            Command::IoLoaded {
                token: u64::MAX,
                name: "\u{0}\u{1b}[2J".to_owned(),
                bytes: vec![0xff, 0x00, 0x50],
                resolved: Some("../../etc/x".to_owned()),
            },
            Command::IoFailed {
                token: 0,
                error: IoError::Http { status: u16::MAX },
            },
            Command::IoWritten {
                token: 1,
                resolved_path: String::new(),
            },
            Command::IoPushed {
                token: 2,
                result: Err("x".repeat(10_000)),
            },
            Command::IoPickerCancelled { token: 3 },
            Command::IoCancel,
            Command::PromptOpenText {
                kind: TextKind::SheetName(SheetId(u32::MAX)),
                initial: "x".repeat(300),
            },
            Command::SheetSelect(usize::MAX),
            Command::SheetNext,
            Command::SheetPrevious,
            Command::SheetRename,
            Command::SheetHover(Some(SheetHit::Tab(usize::MAX))),
            Command::SheetHover(None),
            Command::SheetAdd,
            Command::FileSave,
            Command::FileOpen,
            Command::FileLoadUrl,
            Command::FilePushServer,
            Command::AppQuit,
            Command::PromptOpenText {
                kind: TextKind::Url,
                initial: "https://[".repeat(50),
            },
        ];
        let mut seen: HashSet<CommandId> = HashSet::new();
        for command in commands {
            seen.insert(command.id());
            s.dispatch(command);
        }
        for spec in REGISTRY {
            assert!(seen.contains(&spec.id), "untested CommandId {:?}", spec.id);
        }
        assert!(s.active().row() <= MAX_ROW);
    }

    const NOW: UtcMillis = UtcMillis(1_700_000_000_000);
    const DOS_TIME: u32 = 0x0021_0000;
    /// Largest repeat count a `number-…-repeated` attribute can hold.
    const MAX_REPEAT: &str = "4294967295";

    /// Every regular file under `dir`, sorted, with its bytes.
    fn corpus_files(dir: &str) -> Vec<(String, Vec<u8>)> {
        let root = format!("{}/../../corpus/{dir}", env!("CARGO_MANIFEST_DIR"));
        let mut names: Vec<String> = std::fs::read_dir(&root)
            .expect("corpus directory")
            .map(|entry| {
                entry
                    .expect("corpus entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .filter(|name| !name.ends_with(".expect") && name != "EXPECT" && name != "README.md")
            .collect();
        names.sort();
        names
            .into_iter()
            .map(|name| {
                let bytes = std::fs::read(format!("{root}/{name}")).expect("corpus file");
                (name, bytes)
            })
            .collect()
    }

    /// What a failed open must leave as it was (SC-009): the workbook, undo and redo, unsaved.
    fn snapshot(s: &Session) -> (Vec<u8>, bool, bool, bool) {
        (
            encode(s.calc().workbook(), NOW),
            s.can_undo(),
            s.can_redo(),
            s.document().unsaved,
        )
    }

    /// Opens `name` with `bytes` as the host would natively, over unsaved work, and checks that a
    /// failed open changes nothing. Panics only on a defect.
    fn open_bytes(name: &str, bytes: Vec<u8>) {
        let mut s = Session::new(high_contrast(), HostKind::Native);
        s.dispatch(Command::CellBeginEntry('7'));
        s.dispatch(Command::CellCommitEdit(Then::Stay));
        s.dispatch(Command::FileOpen);
        s.dispatch(Command::PromptFocus(PromptButton::Yes));
        s.dispatch(Command::PromptSubmit);
        for c in name.chars() {
            s.dispatch(Command::PromptInput(c));
        }
        s.dispatch(Command::PromptSubmit);
        let token = s
            .take_effects(NOW)
            .into_iter()
            .find_map(|effect| match effect {
                Effect::ReadFile { token, .. } => Some(token),
                _ => None,
            })
            .expect("a read is pending");
        let before = snapshot(&s);
        s.dispatch(Command::IoLoaded {
            token,
            name: name.to_owned(),
            bytes,
            resolved: None,
        });
        let failed = s
            .status()
            .is_some_and(|status| status.kind == StatusKind::Error);
        if failed {
            assert_eq!(
                snapshot(&s),
                before,
                "a failed open of {name} changed the session"
            );
        }
    }

    /// The package with every repeat count set to the maximum, or `None` when `bytes` is not a
    /// ZIP package. Each part is inflated and written again, so the counts are real XML.
    fn repeats_at_max(bytes: &[u8]) -> Option<Vec<u8>> {
        let limits = ReadLimits::default();
        let package = Package::open(bytes, &limits).ok()?;
        let names: Vec<String> = package.names().map(str::to_owned).collect();
        let mut budget = Budget::new(limits.decompressed_bytes);
        let mut writer = PackageWriter::new();
        for name in names {
            let data = package.read(&name, &mut budget).ok()?;
            let data = maximise_repeats(&data);
            if name == "mimetype" {
                writer.add_stored(&name, &data);
            } else {
                writer.add_deflated(&name, &data);
            }
        }
        Some(writer.finish(DOS_TIME))
    }

    /// Replaces each `number-…-repeated="…"` count in `xml` with the maximum.
    fn maximise_repeats(xml: &[u8]) -> Vec<u8> {
        let mut text = String::from_utf8_lossy(xml).into_owned();
        for key in ["number-columns-repeated=\"", "number-rows-repeated=\""] {
            let mut out = String::new();
            let mut rest = text.as_str();
            while let Some(at) = rest.find(key) {
                let (head, tail) = rest.split_at(at + key.len());
                out.push_str(head);
                match tail.find('"') {
                    Some(end) => {
                        out.push_str(MAX_REPEAT);
                        rest = tail.split_at(end).1;
                    }
                    None => {
                        rest = tail;
                        break;
                    }
                }
            }
            out.push_str(rest);
            text = out;
        }
        text.into_bytes()
    }

    /// Seeded mutations of a valid file: bit flips, truncations, and repeat counts at the maximum.
    fn mutants(bytes: &[u8], rng: &mut Lcg) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        if bytes.is_empty() {
            return out;
        }
        for _ in 0..64 {
            let at = usize::try_from(rng.next()).unwrap_or(0) % bytes.len();
            let bit = 1u8 << (rng.next() % 8);
            let mut flipped = bytes.to_vec();
            if let Some(byte) = flipped.get_mut(at) {
                *byte ^= bit;
            }
            out.push(flipped);
        }
        for _ in 0..16 {
            let keep = usize::try_from(rng.next()).unwrap_or(0) % bytes.len();
            out.push(bytes.get(..keep).unwrap_or_default().to_vec());
        }
        out.extend(repeats_at_max(bytes));
        out
    }

    #[test]
    #[ignore = "hostile-input sweep; run with --ignored"]
    fn every_hostile_file_and_mutated_valid_fixture_opens_without_panic_or_change_on_failure() {
        for (name, bytes) in corpus_files("hostile") {
            open_bytes(&name, bytes);
        }
        let mut rng = Lcg(0x5EED_F00D);
        for (name, bytes) in corpus_files("valid") {
            if name.ends_with(".expect") {
                continue;
            }
            open_bytes(&name, bytes.clone());
            for mutant in mutants(&bytes, &mut rng) {
                open_bytes(&name, mutant);
            }
        }
    }

    /// The mutator behind the repeat-count mutants is itself checked, so the sweep's mutants
    /// are real: every count becomes the maximum, and nothing else changes.
    #[test]
    fn repeat_mutant_sets_every_repeat_count_to_the_maximum() {
        let xml = br#"<r><c table:number-columns-repeated="3"/><row table:number-rows-repeated="2"/><x y="1"/></r>"#;
        let changed = String::from_utf8(maximise_repeats(xml)).expect("utf-8");
        assert_eq!(
            changed,
            r#"<r><c table:number-columns-repeated="4294967295"/><row table:number-rows-repeated="4294967295"/><x y="1"/></r>"#
        );
    }

    #[test]
    fn repeat_mutant_of_a_package_rewrites_the_parts_and_skips_other_files() {
        let mut writer = PackageWriter::new();
        writer.add_stored(
            "mimetype",
            b"application/vnd.oasis.opendocument.spreadsheet",
        );
        writer.add_deflated("content.xml", br#"<c table:number-columns-repeated="2"/>"#);
        let package = writer.finish(DOS_TIME);
        let mutant = repeats_at_max(&package).expect("a package");
        let opened = Package::open(&mutant, &ReadLimits::default()).expect("opens");
        let content = opened
            .read("content.xml", &mut Budget::new(u64::MAX))
            .expect("reads");
        assert!(String::from_utf8_lossy(&content).contains("4294967295"));
        assert!(repeats_at_max(b"id,name\n1,a\n").is_none());
    }
}
