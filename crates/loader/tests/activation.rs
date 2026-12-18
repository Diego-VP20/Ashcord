//! Forces activation in the test process and checks the loader logs.
//! This lives in its own test binary because DllMain runs once per process.

mod common;

#[test]
fn forced_activation_writes_log() {
    let dir = std::env::temp_dir().join(format!("ashcord-active-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    unsafe {
        std::env::set_var("ASHCORD_FORCE", "1");
        std::env::set_var("ASHCORD_LOG_DIR", &dir);
        std::env::set_var("ASHCORD_LOG", "debug");
    }
    common::load_proxy();

    let log = std::fs::read_to_string(dir.join("ashcord.log")).expect("log file was not written");
    eprintln!("{log}");
    assert!(log.contains("Ashcord loader"));
    assert!(log.contains("host:"));
    // The test exe has no version resource, so the build is unknown, and the
    // loader must say so instead of failing.
    assert!(log.contains("client build unknown"));
    assert!(log.contains("loader ready"));
    let _ = std::fs::remove_dir_all(&dir);
}
