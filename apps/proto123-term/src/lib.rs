//! Shared modules of the native terminal front end.

pub mod args;
pub mod effects;
pub mod fs;
pub mod guard;
pub mod translate;

use proto123_engine::{Command, Redraw, Session, UtcMillis};
use std::time::{SystemTime, UNIX_EPOCH};

/// Dispatches one batch of commands, then runs the effects they queued (contracts/host-io.md §1).
/// Results from the effects are dispatched too, and their effects drained, until none remain.
pub fn dispatch_batch(session: &mut Session, commands: Vec<Command>) -> Redraw {
    let mut redraw = Redraw::None;
    for command in commands {
        redraw = combine(redraw, session.dispatch(command).redraw);
    }
    loop {
        let effects = session.take_effects(now());
        if effects.is_empty() {
            return redraw;
        }
        for effect in effects {
            if let Some(result) = effects::run(effect) {
                redraw = combine(redraw, session.dispatch(result).redraw);
            }
        }
    }
}

fn now() -> UtcMillis {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
    UtcMillis(ms)
}

fn combine(a: Redraw, b: Redraw) -> Redraw {
    match (a, b) {
        (Redraw::Full, _) | (_, Redraw::Full) => Redraw::Full,
        (Redraw::Regions, _) | (_, Redraw::Regions) => Redraw::Regions,
        _ => Redraw::None,
    }
}
