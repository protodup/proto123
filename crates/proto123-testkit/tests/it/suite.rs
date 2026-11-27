use proto123_testkit::{check_scenario, scenarios};

#[test]
fn every_shared_scenario_passes_on_the_core() {
    for scenario in scenarios::all() {
        if let Err(message) = check_scenario(&scenario) {
            panic!("{message}");
        }
    }
}

#[test]
fn every_shared_scenario_ends_the_same_on_the_web_and_native_hosts() {
    for scenario in scenarios::all() {
        if let Err(message) = scenarios::s002::check_hosts_agree(&scenario) {
            panic!("{message}");
        }
    }
}
