//! Spec 002 shared-scenario runner (FR-050, SC-012). Every shared scenario is replayed on the web
//! and native hosts, both through `FakeHost`, and must end in the same state. Spec 002 declares no
//! FR-051 difference that a shared scenario would expose, so no scenario gets a per-host expectation.

pub mod us1;
pub mod us2;
pub mod us3;
pub mod us4;
pub mod us5;
pub mod us8;

use crate::fake_host::FakeHost;
use crate::{Scenario, Snapshot, core_kinds, replay_hosted, stamp};
use proto123_engine::{HostKind, UtcMillis};
use proto123_theme::high_contrast;

/// The fixed host clock for every scenario run.
pub const CLOCK: UtcMillis = UtcMillis(1_700_000_000_000);

/// Replays a scenario on one host kind at 80×24 and returns its end snapshot.
pub fn run_on(script: &str, kind: HostKind) -> Result<Snapshot, String> {
    let events = stamp(&core_kinds(script)?);
    let mut host = FakeHost::new(CLOCK);
    let (_, snapshot) = replay_hosted(&events, high_contrast(), kind, &mut host);
    Ok(snapshot)
}

/// Checks that a scenario ends in its expected state on both hosts, and identically on each.
pub fn check_hosts_agree(s: &Scenario) -> Result<(), String> {
    let web = run_on(s.script, HostKind::Web).map_err(|e| format!("scenario {:?}: {e}", s.name))?;
    let native =
        run_on(s.script, HostKind::Native).map_err(|e| format!("scenario {:?}: {e}", s.name))?;
    if web != native {
        return Err(format!(
            "scenario {:?}: web ended {web:?} but native ended {native:?}",
            s.name
        ));
    }
    if web != s.expect {
        return Err(format!(
            "scenario {:?}: expected {:?}, got {web:?}",
            s.name, s.expect
        ));
    }
    Ok(())
}
