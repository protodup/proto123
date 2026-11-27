use proto123_engine::menu::verify;
use proto123_engine::{
    CATALOG_NATIVE, CATALOG_WEB, CommandId, CommandSpec, MenuKind, MenuNode, REGISTRY, StringKey,
    text,
};

fn tree(catalog: &[MenuNode]) -> Vec<(&'static str, Vec<(&'static str, CommandId)>)> {
    catalog
        .iter()
        .map(|root| {
            let children = match root.kind {
                MenuKind::Branch(items) => items
                    .iter()
                    .map(|leaf| match leaf.kind {
                        MenuKind::Leaf(id) => (text(leaf.label), id),
                        MenuKind::Branch(_) => panic!("expected leaf"),
                    })
                    .collect(),
                MenuKind::Leaf(_) => panic!("expected branch"),
            };
            (text(root.label), children)
        })
        .collect()
}

#[test]
fn shipped_catalogs_pass_and_match_contract_trees() {
    assert!(verify(CATALOG_WEB, REGISTRY).is_empty());
    assert!(verify(CATALOG_NATIVE, REGISTRY).is_empty());

    // The web File menu has no Quit: the browser closes the page (FR-051).
    let web_file = vec![
        ("New", CommandId::FileNewWorkbook),
        ("Open", CommandId::FileOpen),
        ("Load URL", CommandId::FileLoadUrl),
        ("Save", CommandId::FileSave),
        ("Push Server", CommandId::FilePushServer),
    ];
    // The native File menu ends with Quit (FR-051, contracts/commands.md).
    let mut native_file = web_file.clone();
    native_file.push(("Quit", CommandId::AppQuit));

    let rest = vec![
        (
            "Edit",
            vec![("Undo", CommandId::EditUndo), ("Redo", CommandId::EditRedo)],
        ),
        (
            "Range",
            vec![
                ("Erase", CommandId::RangeErase),
                ("Copy", CommandId::RangeCopy),
                ("Move", CommandId::RangeMove),
            ],
        ),
        (
            "Worksheet",
            vec![
                ("Add", CommandId::SheetAdd),
                ("Rename", CommandId::SheetRename),
                ("Next", CommandId::SheetNext),
                ("Previous", CommandId::SheetPrevious),
            ],
        ),
        ("View", vec![("Theme", CommandId::ViewCycleTheme)]),
    ];
    let with_file = |file| {
        let mut all = vec![("File", file)];
        all.extend(rest.clone());
        all
    };
    assert_eq!(tree(CATALOG_WEB), with_file(web_file));
    assert_eq!(tree(CATALOG_NATIVE), with_file(native_file));
}

#[test]
fn seeded_bad_catalogs_report_the_menu_path() {
    // 1. Unregistered leaf id.
    let bad_leaf = [MenuNode {
        label: StringKey::MenuFile,
        desc: StringKey::MenuFileDesc,
        trigger: 'F',
        kind: MenuKind::Branch(&[MenuNode {
            label: StringKey::MenuFileNew,
            desc: StringKey::MenuFileNewDesc,
            trigger: 'N',
            kind: MenuKind::Leaf(CommandId::FileNewWorkbook),
        }]),
    }];
    let empty_registry: &[CommandSpec] = &[];
    let v = verify(&bad_leaf, empty_registry);
    assert!(
        v.iter()
            .any(|x| x.path == "/File/New" && x.message.contains("unregistered")),
        "{v:?}"
    );

    // 2. Duplicate trigger at the same level.
    let dup_trigger = [
        MenuNode {
            label: StringKey::MenuFile,
            desc: StringKey::MenuFileDesc,
            trigger: 'F',
            kind: MenuKind::Leaf(CommandId::FileNewWorkbook),
        },
        MenuNode {
            label: StringKey::MenuEdit,
            desc: StringKey::MenuEditDesc,
            trigger: 'F',
            kind: MenuKind::Leaf(CommandId::EditUndo),
        },
    ];
    let v = verify(&dup_trigger, REGISTRY);
    assert!(
        v.iter()
            .any(|x| x.path == "/Edit" && x.message.contains("duplicate trigger")),
        "{v:?}"
    );

    // 3. Trigger not equal to label's first letter.
    let bad_trigger = [MenuNode {
        label: StringKey::MenuView,
        desc: StringKey::MenuViewDesc,
        trigger: 'X',
        kind: MenuKind::Leaf(CommandId::ViewCycleTheme),
    }];
    let v = verify(&bad_trigger, REGISTRY);
    assert!(
        v.iter()
            .any(|x| x.path == "/View" && x.message.contains("first letter")),
        "{v:?}"
    );
}
