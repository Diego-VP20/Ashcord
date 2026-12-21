//! `ashcord-check`: the pattern checker.
//!
//! Reads a `Discord.exe` from disk (nothing is executed or modified), resolves
//! every signature of every patch in the catalogue, runs each patch's extra
//! verification, and reports what broke. Run it against each new Discord build
//! before adding the build to `KNOWN_BUILDS` (see `docs/updating.md`). Without
//! an exe it checks the newest Phoenix installed for this user.
//!
//! ```text
//! ashcord-check [Discord.exe | --latest <channel>] [--theme <file.toml>] [--tokens] [--imports] [--verbose]
//! ```
//!
//! Exit status: 0 when everything resolves, 1 when something broke, 2 on bad
//! usage or an unreadable file.

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

use ashcord_mods::catalogue::{self, HOOK_BUILDS, KNOWN_BUILDS, PATCHES};
use ashcord_mods::theme::{self, builtin, file::ThemeFile};
use ashcord_patch::{Image, Support, VersionInfo};

mod download;
mod research;

const USAGE: &str =
    "usage: ashcord-check [Discord.exe | --latest <channel>] [--theme <file.toml>] [--tokens] [--imports] [--verbose]

Resolves every Ashcord signature against a Discord build and reports which broke.
Without Discord.exe, checks the newest Phoenix installed for this user.

  --latest <channel>  download the newest build of stable, ptb or canary from
                      Discord (checked against its SHA-256) and check that
  --builds <dir>      where --latest keeps builds (default: phoenix-builds)
  --theme <file>  also check a theme file against this build's colour tokens
  --tokens        list this build's colour token names (for theme authors)
  --imports       list the Windows functions this build imports (for hook authors)
  --verbose       show every hit of every signature

Mapping Phoenix (addresses are RVAs in hex):
  --find <text>         where text is, and the code and tables that use it
  --pattern <bytes>     code matching an IDA-style pattern, like 48 8D ?? E8
  --refs <rva>          what refers to an address
  --refs-in <rva> [len] code that loads any address in a range (256; hex ok)
  --xrefs <rva> [len]   any instruction touching a range, SSE and cmp too (16)
  --disasm <rva> [n]    n instructions from rva (default 40), annotated
  --function <rva>      the whole function containing rva
  --qwords <rva> [n]    n 8-byte values (default 16), annotated";

struct Args {
    research: Vec<Research>,
    exe: PathBuf,
    theme: Option<PathBuf>,
    tokens: bool,
    verbose: bool,
    imports: bool,
}

enum Research {
    Find(String),
    Pattern(String),
    Refs(u32),
    /// Code that loads any address in `[rva, rva + len)`.
    RefsIn(u32, u32),
    Xrefs(u32, u32),
    Disasm(u32, usize),
    Function(u32),
    Qwords(u32, usize),
}

fn parse_args() -> Result<Args, String> {
    let mut exe = None;
    let mut theme = None;
    let mut tokens = false;
    let mut verbose = false;
    let mut imports = false;
    let mut research = Vec::new();
    let mut latest = None;
    let mut builds = PathBuf::from("phoenix-builds");
    let mut it = std::env::args_os().skip(1).peekable();
    while let Some(arg) = it.next() {
        match arg.to_str() {
            Some("-h" | "--help") => return Err(String::new()),
            Some("--theme") => {
                theme = Some(PathBuf::from(it.next().ok_or("--theme needs a file")?))
            }
            Some("--latest") => {
                latest = Some(
                    it.next()
                        .ok_or("--latest needs a channel")?
                        .to_string_lossy()
                        .into_owned(),
                )
            }
            Some("--builds") => builds = PathBuf::from(it.next().ok_or("--builds needs a folder")?),
            Some("--tokens") => tokens = true,
            Some("--imports") => imports = true,
            Some("--verbose" | "-v") => verbose = true,
            Some("--pattern") => {
                let p = it.next().ok_or("--pattern needs bytes")?;
                research.push(Research::Pattern(p.to_string_lossy().into_owned()));
            }
            Some("--find") => {
                let text = it.next().ok_or("--find needs text")?;
                research.push(Research::Find(text.to_string_lossy().into_owned()));
            }
            Some(
                flag
                @ ("--refs" | "--refs-in" | "--xrefs" | "--disasm" | "--function" | "--qwords"),
            ) => {
                let flag = flag.to_owned();
                let rva = it.next().ok_or(format!("{flag} needs an RVA"))?;
                let rva = research::parse_rva(&rva.to_string_lossy())?;
                let mut count = |default: usize| -> usize {
                    match it.peek().and_then(|n| {
                        let n = n.to_str()?;
                        match n.strip_prefix("0x") {
                            Some(hex) => usize::from_str_radix(hex, 16).ok(),
                            None => n.parse().ok(),
                        }
                    }) {
                        Some(n) => {
                            it.next();
                            n
                        }
                        None => default,
                    }
                };
                research.push(match flag.as_str() {
                    "--refs" => Research::Refs(rva),
                    "--refs-in" => Research::RefsIn(rva, count(256) as u32),
                    "--xrefs" => Research::Xrefs(rva, count(16) as u32),
                    "--disasm" => Research::Disasm(rva, count(40)),
                    "--function" => Research::Function(rva),
                    _ => Research::Qwords(rva, count(16)),
                });
            }
            Some(s) if s.starts_with('-') => return Err(format!("unknown option {s}")),
            _ if exe.is_none() => exe = Some(PathBuf::from(arg)),
            _ => return Err("more than one exe given".into()),
        }
    }
    let exe = match (exe, &latest) {
        (Some(_), Some(_)) => return Err("give a Discord.exe or --latest, not both".into()),
        (Some(e), None) => e,
        (None, Some(channel)) => {
            let l = download::latest(channel)?;
            eprintln!("{channel}: {}", l.version);
            download::fetch(&l, &builds)?
        }
        (None, None) => installed().ok_or("no Discord.exe given, and no Phoenix installed")?,
    };
    Ok(Args {
        exe,
        research,
        theme,
        tokens,
        verbose,
        imports,
    })
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            if !e.is_empty() {
                eprintln!("error: {e}\n");
            }
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    let started = Instant::now();
    let bytes = match std::fs::read(&args.exe) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("error: can't read {}: {e}", args.exe.display());
            return ExitCode::from(2);
        }
    };
    let image = match Image::parse_file(&bytes) {
        Ok(i) => i,
        Err(e) => {
            eprintln!("error: {}: {e}", args.exe.display());
            return ExitCode::from(2);
        }
    };

    if !args.research.is_empty() {
        for r in &args.research {
            match r {
                Research::Find(text) => research::find(&image, text),
                Research::Pattern(p) => research::pattern(&image, p),
                Research::Refs(rva) => {
                    println!("{rva:#x}");
                    research::refs(&image, *rva)
                }
                Research::RefsIn(rva, len) => research::refs_in(&image, *rva, *len),
                Research::Xrefs(rva, len) => research::xrefs(&image, *rva, *len),
                Research::Disasm(rva, n) => research::disasm(&image, *rva, *n),
                Research::Function(rva) => research::function(&image, *rva),
                Research::Qwords(rva, n) => research::qwords(&image, *rva, *n),
            }
            println!();
        }
        return ExitCode::SUCCESS;
    }

    let build = image
        .version_resource()
        .and_then(VersionInfo::parse)
        .and_then(|v| v.build());
    let known = catalogue::is_known(build);
    println!("{}", args.exe.display());
    match build {
        Some(b) => println!(
            "build {b} ({})",
            if known {
                "known"
            } else {
                "not in KNOWN_BUILDS"
            }
        ),
        None => println!("build unknown (no readable version resource)"),
    }
    println!(
        "{} MB, {} sections, {} code\n",
        bytes.len() / (1024 * 1024),
        image.sections.len(),
        image
            .code_sections()
            .map(|s| s.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    );

    if args.imports {
        print_imports(&image);
        return ExitCode::SUCCESS;
    }

    let mut broken = 0usize;
    let mut total = 0usize;
    let mut broken_hooks = Vec::new();
    let mut broken_in_hooks = 0usize;
    for patch in PATCHES {
        let info = &patch.info;
        let broken_before = broken;
        let support = match info.support {
            Support::AnyBuild => "any build".to_owned(),
            Support::Builds(list) => format!("builds {list:?}"),
        };
        let covered = info.support.covers(build.map(|b| b.number));
        println!(
            "[{}] {} ({support}{})",
            info.id,
            info.name,
            if covered {
                ""
            } else {
                "; does NOT cover this build"
            }
        );
        for (sig, result) in info.resolve_all(&image) {
            total += 1;
            let when = if sig.runtime { "runtime" } else { "check" };
            match result {
                Ok(r) => {
                    println!(
                        "  ok    {:<22} {when:<7} {:#010x}  ({} hit{})",
                        sig.name,
                        r.rva,
                        r.hits,
                        if r.hits == 1 { "" } else { "s" }
                    );
                    if args.verbose
                        && let Ok(hits) = sig.hits(&image)
                    {
                        for h in hits {
                            println!("          hit {h:#010x}");
                        }
                    }
                }
                Err(e) => {
                    broken += 1;
                    println!("  FAIL  {:<22} {when:<7} {e}", sig.name);
                }
            }
        }
        if let Some(verify) = patch.verify {
            total += 1;
            match verify(&image) {
                Ok(what) => println!("  ok    verify                         {what}"),
                Err(e) => {
                    broken += 1;
                    println!("  FAIL  verify                         {e}");
                }
            }
        }
        if broken > broken_before && catalogue::is_hook(info) {
            broken_hooks.push(info.id);
            broken_in_hooks += broken - broken_before;
        }
        println!();
    }

    if args.tokens || args.theme.is_some() {
        match builtin::locate(&image) {
            Err(e) => {
                broken += 1;
                println!("theme file: {e}");
            }
            Ok(b) => {
                if args.tokens {
                    print_tokens(&b);
                }
                if let Some(path) = &args.theme
                    && !check_theme(&b, path)
                {
                    broken += 1;
                }
            }
        }
    }

    println!(
        "{}/{} checks passed in {:.1?}",
        total.saturating_sub(broken).min(total),
        total,
        started.elapsed()
    );
    let Some(b) = build.map(|b| b.number) else {
        return if broken > 0 {
            ExitCode::from(1)
        } else {
            ExitCode::SUCCESS
        };
    };
    for line in advice(b, broken - broken_in_hooks, &broken_hooks) {
        println!("{line}");
    }
    if broken > 0 {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

fn print_tokens(b: &builtin::Builtin) {
    println!("colour tokens:");
    for t in &b.themes {
        println!(
            "  theme {:?} (id {}, {}): {} colors, {} high_contrast",
            t.name,
            t.id,
            t.mode,
            t.colors.len(),
            t.high_contrast.len()
        );
    }
    let mut names: Vec<&str> = b
        .themes
        .iter()
        .flat_map(|t| t.colors.iter().map(|c| c.name.as_str()))
        .collect();
    names.sort_unstable();
    names.dedup();
    for n in names {
        println!("  {n}");
    }
    println!();
}

fn check_theme(b: &builtin::Builtin, path: &std::path::Path) -> bool {
    println!("theme {}:", path.display());
    let theme = match ThemeFile::load(path) {
        Ok(t) => t,
        Err(e) => {
            println!("  FAIL  {e}\n");
            return false;
        }
    };
    let plan = theme::plan(&b.themes, &theme);
    for w in &plan.warnings {
        println!("  warn  {w}");
    }
    for (id, n) in &plan.per_theme {
        println!("  {id}: {n} value(s) change");
    }
    println!();
    true
}

/// Lists every imported function by DLL. Functions imported here (not
/// delay-loaded) can be hooked through the import address table, which keeps
/// working across Discord builds because it doesn't depend on code layout.
fn print_imports(image: &Image<'_>) {
    let mut imports = image.imports();
    imports.sort_by(|a, b| {
        (a.dll.to_ascii_lowercase(), &a.name).cmp(&(b.dll.to_ascii_lowercase(), &b.name))
    });
    let mut current = String::new();
    for i in &imports {
        if !i.dll.eq_ignore_ascii_case(&current) {
            current = i.dll.clone();
            println!("\n{}", i.dll);
        }
        let name = match (&i.name, i.ordinal) {
            (Some(n), _) => n.clone(),
            (None, Some(o)) => format!("#{o}"),
            (None, None) => "?".into(),
        };
        let delay = if i.delay { "  (delay-loaded)" } else { "" };
        println!("  {name:<40} slot {:#010x}{delay}", i.slot);
    }
    println!("\n{} imports", imports.len());
}

/// The newest `Discord.exe` under `%LOCALAPPDATA%\Discord\phoenix-<version>`.
fn installed() -> Option<PathBuf> {
    let root = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Discord");
    let version = |name: &str| -> Option<Vec<u32>> {
        name.strip_prefix("phoenix-")?
            .split('.')
            .map(|p| p.parse().ok())
            .collect()
    };
    let newest = std::fs::read_dir(root)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let exe = e.path().join("Discord.exe");
            Some((version(&name)?, exe)).filter(|(_, exe)| exe.is_file())
        })
        .max_by(|a, b| a.0.cmp(&b.0))?;
    Some(newest.1)
}

/// What to change in `crates/mods/src/catalogue.rs` for build `b`, given how
/// many checks broke outside the hooks and which hooks broke.
fn advice(b: u32, broken_elsewhere: usize, broken_hooks: &[&str]) -> Vec<String> {
    let known = KNOWN_BUILDS.contains(&b);
    let hooked = HOOK_BUILDS.contains(&b);
    let mut out = Vec::new();
    if broken_elsewhere > 0 {
        out.push(format!(
            "{broken_elsewhere} broken outside the hooks. Fix them before adding {b} to KNOWN_BUILDS (see docs/updating.md)."
        ));
    } else if !known {
        out.push(format!(
            "Everything outside the hooks resolves: add {b} to KNOWN_BUILDS (now {KNOWN_BUILDS:?}) in crates/mods/src/catalogue.rs."
        ));
    }
    if !broken_hooks.is_empty() {
        out.push(format!(
            "Hooks that broke: {}. They stay off on {b} until fixed{}.",
            broken_hooks.join(", "),
            if hooked {
                ", but HOOK_BUILDS lists it: take it out"
            } else {
                ""
            }
        ));
    } else if !hooked {
        out.push(format!(
            "Every hook's checks pass: try them in a running client (docs/updating.md), then add {b} to HOOK_BUILDS (now {HOOK_BUILDS:?})."
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advises_on_a_new_build() {
        let all_good = advice(1, 0, &[]);
        assert!(
            all_good[0].contains("add 1 to KNOWN_BUILDS"),
            "{all_good:?}"
        );
        assert!(all_good[1].contains("add 1 to HOOK_BUILDS"), "{all_good:?}");

        let hooks_broke = advice(1, 0, &["message-menu"]);
        assert_eq!(hooks_broke.len(), 2);
        assert!(hooks_broke[1].contains("message-menu"), "{hooks_broke:?}");

        let other_broke = advice(1, 2, &[]);
        assert!(other_broke[0].contains("2 broken"), "{other_broke:?}");
    }

    #[test]
    fn says_nothing_on_a_checked_build() {
        let b = HOOK_BUILDS[0];
        assert!(KNOWN_BUILDS.contains(&b));
        assert!(advice(b, 0, &[]).is_empty());
    }
}
