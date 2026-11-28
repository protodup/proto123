//! L4 engine: session state, interaction modes, the command registry, and the
//! command handlers. Every state change goes through [`Session::dispatch`].

mod announce;
mod command;
pub mod document;
mod edit;
mod entry;
mod file_cmds;
pub mod files;
mod history;
pub mod io;
pub mod menu;
pub mod menu_catalog;
mod nav;
mod point;
mod prompt;
mod session;
pub mod sheets;
mod strings;
pub mod url;

pub use command::{
    CaretKey, Command, CommandId, CommandSpec, HomeKind, PromptButton, REGISTRY, Then,
};
pub use document::{Document, Source, SourceFormat};
pub use entry::{EntryError, classify_entry};
pub use file_cmds::left_out_label;
pub use io::{Effect, FetchMode, Intent, IoError, Pending, PendingKind, StartupConfig, UtcMillis};
pub use menu::MenuState;
pub use menu_catalog::{CATALOG_NATIVE, CATALOG_WEB, MenuKind, MenuNode, catalog};
pub use point::{PointState, is_point_eligible};
pub use prompt::{ConfirmKind, Continuation, Prompt, RangePromptKind, TextKind};
pub use session::{
    DETAIL_MAX_CHARS, EditState, HostKind, Mode, Outcome, Redraw, Session, Status, StatusArgs,
    StatusKind, Viewport,
};
pub use sheets::{SheetHit, SheetView};
pub use strings::{StringKey, fill, text};
