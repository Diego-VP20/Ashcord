//! Loads the proxy into a non-Discord host and checks that it stays a plain
//! forwarder. This lives in its own test binary so the environment is set up
//! before DllMain runs (DllMain runs only once per process).

mod common;

use common::*;

#[test]
fn stays_inactive_in_other_hosts() {
    let dir = std::env::temp_dir().join(format!("ashcord-inactive-{}", std::process::id()));
    // SAFETY: no other test in this binary reads the environment concurrently
    // in a way that matters; the variable only redirects the log directory.
    unsafe { std::env::set_var("ASHCORD_LOG_DIR", &dir) };
    load_proxy();
    assert!(
        !dir.join("ashcord.log").exists(),
        "loader activated in a non-Discord host"
    );
}
