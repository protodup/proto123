use proto123_engine::menu::verify;
use proto123_engine::{CATALOG_NATIVE, CATALOG_WEB, REGISTRY};
use std::process::ExitCode;

/// Checks both menu trees (web and native, contracts/commands.md). Each violation names its tree,
/// so a broken web entry is not mistaken for a native one.
pub fn run() -> ExitCode {
    let trees = [("web", CATALOG_WEB), ("native", CATALOG_NATIVE)];
    let mut failed = false;
    for (name, catalog) in trees {
        let violations = verify(catalog, REGISTRY);
        if violations.is_empty() {
            println!(
                "menu-commands: {name} tree ok ({} commands)",
                REGISTRY.len()
            );
        }
        for v in &violations {
            println!("menu-commands: {name} tree: {v}");
            failed = true;
        }
    }
    if failed {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}
