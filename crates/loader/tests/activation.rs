//! Forces activation in the test process and checks the loader logs.
//! This lives in its own test binary because DllMain runs once per process.

mod common;

#[test]
fn forced_activation_writes_log() {
    let dir = std::env::temp_dir().join(format!("ashcord-active-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    // Keep settings and state out of the real profile, and don't pop up the
    // unknown-build dialog: the test exe has no Discord build.
    let config = dir.join("config");
    std::fs::create_dir_all(&config).unwrap();
    std::fs::write(config.join("settings.toml"), "warn_unknown_build = false\n").unwrap();
    unsafe {
        std::env::set_var("ASHCORD_FORCE", "1");
        std::env::set_var("ASHCORD_LOG_DIR", &dir);
        std::env::set_var("ASHCORD_LOG", "debug");
        std::env::set_var("ASHCORD_CONFIG_DIR", &config);
        std::env::set_var("ASHCORD_STATE_DIR", dir.join("state"));
    }
    common::load_loader();

    let log = std::fs::read_to_string(dir.join("ashcord.log")).expect("log file was not written");
    eprintln!("{log}");
    assert!(log.contains("Ashcord loader"));
    assert!(log.contains("host:"));
    // The test exe has no version resource, so the build is unknown, and the
    // loader must say so instead of failing.
    assert!(log.contains("client build unknown"));
    assert!(log.contains("loader ready"));
    // An unknown build runs unmodded.
    assert!(log.contains("running unmodded"));
    let _ = std::fs::remove_dir_all(&dir);
}
