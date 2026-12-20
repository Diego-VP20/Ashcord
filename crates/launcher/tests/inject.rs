//! End-to-end check: the launcher starts a suspended client, injects the real
//! loader DLL, resumes the client and forwards its arguments unchanged.
//! This test lives here (not in the loader crate) because it exercises the
//! launcher and loader together.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

/// Builds `ashcord_loader.dll` and asks cargo where it put it. See the same helper in
/// `crates/loader/tests/common/mod.rs`.
fn built_loader_dll() -> PathBuf {
    static DLL: OnceLock<PathBuf> = OnceLock::new();
    DLL.get_or_init(build_loader_dll).clone()
}

fn build_loader_dll() -> PathBuf {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let manifest = workspace_root().join("crates/loader/Cargo.toml");
    let mut cmd = Command::new(cargo);
    cmd.args(["build", "--lib", "--message-format=json-render-diagnostics"])
        .arg("--manifest-path")
        .arg(&manifest)
        .stderr(Stdio::inherit());
    if !cfg!(debug_assertions) {
        cmd.arg("--release");
    }
    let out = cmd
        .output()
        .expect("failed to run cargo to build the loader");
    assert!(out.status.success(), "cargo build of the loader failed");

    let stdout = String::from_utf8_lossy(&out.stdout);
    stdout
        .lines()
        .filter(|line| line.contains(r#""reason":"compiler-artifact""#))
        .flat_map(json_filenames)
        .map(PathBuf::from)
        .find(|path| {
            path.file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case("ashcord_loader.dll"))
        })
        .unwrap_or_else(|| panic!("cargo built the loader but reported no ashcord_loader.dll"))
}

fn json_filenames(line: &str) -> Vec<String> {
    let Some(start) = line.find(r#""filenames":["#) else {
        return Vec::new();
    };
    let mut rest = &line[start + r#""filenames":["#.len()..];
    let mut names = Vec::new();
    while let Some(body) = rest.strip_prefix('"') {
        let mut name = String::new();
        let mut chars = body.char_indices();
        let end = loop {
            match chars.next() {
                Some((_, '\\')) => name.extend(chars.next().map(|(_, c)| c)),
                Some((i, '"')) => break i,
                Some((_, c)) => name.push(c),
                None => return names,
            }
        };
        names.push(name);
        rest = body[end + 1..].trim_start_matches(',');
    }
    names
}

fn compile_fixture(output: &Path) {
    let source = output.parent().unwrap().join("fixture.rs");
    std::fs::write(
        &source,
        r#"
use std::io::Write;

fn main() {
    let mut out = String::new();
    for arg in std::env::args_os().skip(1) {
        out.push_str(&arg.to_string_lossy());
        out.push('\n');
    }
    if let Some(path) = std::env::var_os("ASHCORD_TEST_MARKER") {
        let mut file = std::fs::File::create(path).unwrap();
        file.write_all(out.as_bytes()).unwrap();
    }
    if let (Some(log_dir), Some(out)) = (
        std::env::var_os("ASHCORD_LOG_DIR"),
        std::env::var_os("ASHCORD_TEST_BEFORE"),
    ) {
        let log = std::path::Path::new(&log_dir).join("ashcord.log");
        let loaded = std::fs::read_to_string(log)
            .is_ok_and(|text| text.contains("loader ready"));
        std::fs::write(out, if loaded { "loader ran first" } else { "loader ran late" }).unwrap();
    }
}
"#,
    )
    .unwrap();
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let out = Command::new(rustc)
        .args(["--edition=2024", "-C", "target-feature=+crt-static"])
        .arg(&source)
        .arg("-o")
        .arg(output)
        .output()
        .expect("failed to run rustc for the test fixture");
    assert!(
        out.status.success(),
        "rustc failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

struct TestEnv {
    tmp: PathBuf,
    launcher: PathBuf,
    config: PathBuf,
    logs: PathBuf,
}

fn setup(name: &str) -> TestEnv {
    let tmp = std::env::temp_dir().join(format!("ashcord-launcher-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let bin_dir = tmp.join("bin");
    let config = tmp.join("config");
    let logs = tmp.join("logs");
    for dir in [&bin_dir, &config, &logs] {
        std::fs::create_dir_all(dir).unwrap();
    }

    let launcher = bin_dir.join("ashcord.exe");
    let dll = bin_dir.join("ashcord_loader.dll");
    std::fs::copy(env!("CARGO_BIN_EXE_ashcord"), &launcher).unwrap();
    std::fs::copy(built_loader_dll(), &dll).unwrap();
    std::fs::write(
        config.join("settings.toml"),
        "unknown_build = \"unmodded\"\nwarn_unknown_build = false\n",
    )
    .unwrap();

    TestEnv {
        tmp,
        launcher,
        config,
        logs,
    }
}

#[test]
fn launches_paused_client_and_loads_loader() {
    let env = setup("inject");
    let tmp = &env.tmp;
    // The loader only patches a client in a phoenix-<version> folder.
    let client_dir = tmp.join("phoenix-0.0.1");
    std::fs::create_dir_all(&client_dir).unwrap();
    let client = client_dir.join("Discord.exe");
    compile_fixture(&client);

    let marker = tmp.join("marker.txt");
    let before = tmp.join("loader_before_main.txt");
    let passthrough = [
        "--start-minimized",
        "two words",
        "quote\"here",
        "trail\\",
        "a b\\",
        "",
    ];
    let mut cmd = Command::new(&env.launcher);
    cmd.current_dir(tmp)
        .arg("--client")
        .arg(&client)
        .arg("--wait")
        .arg("--");
    for arg in passthrough {
        cmd.arg(OsString::from(arg));
    }
    cmd.env("ASHCORD_LOG_DIR", &env.logs)
        .env("ASHCORD_LOG", "debug")
        .env("ASHCORD_CONFIG_DIR", &env.config)
        .env("ASHCORD_STATE_DIR", tmp.join("state"))
        .env("ASHCORD_TEST_MARKER", &marker)
        .env("ASHCORD_TEST_BEFORE", &before)
        .env_remove("ASHCORD_DISABLE")
        .env_remove("ASHCORD_FORCE");
    let out = cmd.output().expect("failed to start launcher");
    assert!(
        out.status.success(),
        "launcher failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let marker_text = std::fs::read_to_string(&marker).expect("client did not run");
    let expected: String = passthrough.iter().map(|a| format!("{a}\n")).collect();
    assert_eq!(marker_text, expected);
    assert_eq!(
        std::fs::read_to_string(&before).unwrap(),
        "loader ran first",
        "loader did not finish before the client's entry point"
    );

    let log = std::fs::read_to_string(env.logs.join("ashcord.log")).expect("loader log missing");
    assert!(log.contains("Ashcord loader"), "{log}");
    assert!(log.contains("loader ready"), "{log}");
    assert!(log.contains("running unmodded"), "{log}");

    let _ = std::fs::remove_dir_all(tmp);
}

#[test]
fn auto_detects_newest_phoenix_install() {
    let env = setup("discover");
    let tmp = &env.tmp;
    let local = tmp.join("local");
    let discord = local.join("Discord");
    let old = discord.join("app-1.0.9275");
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join("Discord.exe"), b"not a PE image").unwrap();
    // Newer folder without the client exe must be ignored.
    std::fs::create_dir_all(discord.join("phoenix-9.0.0")).unwrap();
    let newest = discord.join("phoenix-2.0.101989");
    std::fs::create_dir_all(&newest).unwrap();
    compile_fixture(&newest.join("Discord.exe"));

    let marker = tmp.join("marker.txt");
    let out = Command::new(&env.launcher)
        .arg("--wait")
        .env("LOCALAPPDATA", &local)
        .env("ASHCORD_LOG_DIR", &env.logs)
        .env("ASHCORD_CONFIG_DIR", &env.config)
        .env("ASHCORD_STATE_DIR", tmp.join("state"))
        .env("ASHCORD_TEST_MARKER", &marker)
        .env_remove("ASHCORD_DISABLE")
        .env_remove("ASHCORD_FORCE")
        .output()
        .expect("failed to start launcher");
    assert!(
        out.status.success(),
        "launcher failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(marker.is_file(), "the phoenix client did not run");
    let log = std::fs::read_to_string(env.logs.join("ashcord.log")).expect("loader log missing");
    assert!(log.contains("running unmodded"), "{log}");

    let _ = std::fs::remove_dir_all(tmp);
}
