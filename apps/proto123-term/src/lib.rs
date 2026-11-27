//! Shared modules of the native terminal front end.

pub mod args;
pub mod effects;
pub mod fs;
pub mod guard;
pub mod http;
pub mod translate;

use effects::{Runner, Step};
use proto123_engine::{Command, Redraw, Session, StartupConfig, UtcMillis};
use std::time::{SystemTime, UNIX_EPOCH};

/// What one dispatch changed: how much to repaint, and whether the loop must end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Batch {
    pub redraw: Redraw,
    pub quit: bool,
}

/// Dispatches one batch of commands, then runs the effects they queued (contracts/host-io.md §1).
/// Results from the effects are dispatched too, and their effects drained, until none remain.
pub fn dispatch_batch(session: &mut Session, runner: &mut Runner, commands: Vec<Command>) -> Batch {
    let mut batch = Batch {
        redraw: Redraw::None,
        quit: false,
    };
    for command in commands {
        batch.redraw = combine(batch.redraw, session.dispatch(command).redraw);
    }
    settle(session, runner, &mut batch);
    batch
}

/// Starts the session with what the command line named (FR-037): queues the startup load and runs
/// its effects, so a local file is loaded before the first frame.
pub fn start(session: &mut Session, runner: &mut Runner, config: StartupConfig) -> Batch {
    session.start(config);
    dispatch_batch(session, runner, Vec::new())
}

/// Dispatches the results of fetches that finished while the loop was waiting (research R23).
pub fn pump(session: &mut Session, runner: &mut Runner) -> Batch {
    let mut batch = Batch {
        redraw: Redraw::None,
        quit: false,
    };
    for command in runner.try_results() {
        batch.redraw = combine(batch.redraw, session.dispatch(command).redraw);
    }
    settle(session, runner, &mut batch);
    batch
}

/// Runs queued effects until none remain, folding their results into `batch`.
fn settle(session: &mut Session, runner: &mut Runner, batch: &mut Batch) {
    loop {
        let effects = session.take_effects(now());
        if effects.is_empty() {
            return;
        }
        for effect in effects {
            match runner.run(effect) {
                Step::Nothing => {}
                Step::Result(command) => {
                    batch.redraw = combine(batch.redraw, session.dispatch(command).redraw);
                }
                Step::Quit => batch.quit = true,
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
