//! Static Slash Command Bar catalog (FR-026, contracts/commands.md "Menu tree").
//! Checked by `menu::verify` and `cargo xtask menu-commands`.

use crate::command::CommandId;
use crate::strings::StringKey;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuKind {
    Branch(&'static [MenuNode]),
    Leaf(CommandId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuNode {
    pub label: StringKey,
    pub desc: StringKey,
    pub trigger: char,
    pub kind: MenuKind,
}

const FILE_ITEMS: &[MenuNode] = &[
    MenuNode {
        label: StringKey::MenuFileNew,
        desc: StringKey::MenuFileNewDesc,
        trigger: 'N',
        kind: MenuKind::Leaf(CommandId::FileNewWorkbook),
    },
    MenuNode {
        label: StringKey::MenuFileOpen,
        desc: StringKey::MenuFileOpenDesc,
        trigger: 'O',
        kind: MenuKind::Leaf(CommandId::FileOpen),
    },
    MenuNode {
        label: StringKey::MenuFileSave,
        desc: StringKey::MenuFileSaveDesc,
        trigger: 'S',
        kind: MenuKind::Leaf(CommandId::FileSave),
    },
];

const EDIT_ITEMS: &[MenuNode] = &[
    MenuNode {
        label: StringKey::MenuEditUndo,
        desc: StringKey::MenuEditUndoDesc,
        trigger: 'U',
        kind: MenuKind::Leaf(CommandId::EditUndo),
    },
    MenuNode {
        label: StringKey::MenuEditRedo,
        desc: StringKey::MenuEditRedoDesc,
        trigger: 'R',
        kind: MenuKind::Leaf(CommandId::EditRedo),
    },
];

const RANGE_ITEMS: &[MenuNode] = &[
    MenuNode {
        label: StringKey::MenuRangeErase,
        desc: StringKey::MenuRangeEraseDesc,
        trigger: 'E',
        kind: MenuKind::Leaf(CommandId::RangeErase),
    },
    MenuNode {
        label: StringKey::MenuRangeCopy,
        desc: StringKey::MenuRangeCopyDesc,
        trigger: 'C',
        kind: MenuKind::Leaf(CommandId::RangeCopy),
    },
    MenuNode {
        label: StringKey::MenuRangeMove,
        desc: StringKey::MenuRangeMoveDesc,
        trigger: 'M',
        kind: MenuKind::Leaf(CommandId::RangeMove),
    },
];

const WORKSHEET_ITEMS: &[MenuNode] = &[
    MenuNode {
        label: StringKey::MenuWorksheetAdd,
        desc: StringKey::MenuWorksheetAddDesc,
        trigger: 'A',
        kind: MenuKind::Leaf(CommandId::SheetAdd),
    },
    MenuNode {
        label: StringKey::MenuWorksheetRename,
        desc: StringKey::MenuWorksheetRenameDesc,
        trigger: 'R',
        kind: MenuKind::Leaf(CommandId::SheetRename),
    },
    MenuNode {
        label: StringKey::MenuWorksheetNext,
        desc: StringKey::MenuWorksheetNextDesc,
        trigger: 'N',
        kind: MenuKind::Leaf(CommandId::SheetNext),
    },
    MenuNode {
        label: StringKey::MenuWorksheetPrevious,
        desc: StringKey::MenuWorksheetPreviousDesc,
        trigger: 'P',
        kind: MenuKind::Leaf(CommandId::SheetPrevious),
    },
];

const VIEW_ITEMS: &[MenuNode] = &[MenuNode {
    label: StringKey::MenuViewTheme,
    desc: StringKey::MenuViewThemeDesc,
    trigger: 'T',
    kind: MenuKind::Leaf(CommandId::ViewCycleTheme),
}];

/// The menu tree: File, Edit, Range, Worksheet, View (Spec 002 contracts/commands.md).
pub const CATALOG: &[MenuNode] = &[
    MenuNode {
        label: StringKey::MenuFile,
        desc: StringKey::MenuFileDesc,
        trigger: 'F',
        kind: MenuKind::Branch(FILE_ITEMS),
    },
    MenuNode {
        label: StringKey::MenuEdit,
        desc: StringKey::MenuEditDesc,
        trigger: 'E',
        kind: MenuKind::Branch(EDIT_ITEMS),
    },
    MenuNode {
        label: StringKey::MenuRange,
        desc: StringKey::MenuRangeDesc,
        trigger: 'R',
        kind: MenuKind::Branch(RANGE_ITEMS),
    },
    MenuNode {
        label: StringKey::MenuWorksheet,
        desc: StringKey::MenuWorksheetDesc,
        trigger: 'W',
        kind: MenuKind::Branch(WORKSHEET_ITEMS),
    },
    MenuNode {
        label: StringKey::MenuView,
        desc: StringKey::MenuViewDesc,
        trigger: 'V',
        kind: MenuKind::Branch(VIEW_ITEMS),
    },
];
