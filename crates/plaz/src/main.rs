#![warn(clippy::wildcard_enum_match_arm)]
// musl's own malloc serialises threads; this also replaces it for the C code of the grammars.
#[cfg(target_env = "musl")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use plaz::changes::hook::{self, Installed};
use plaz::setup::{self, Scope};
use std::ffi::OsStr;
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "usage: plaz build [--source DIR] [--vault DIR] | plaz setup [--source DIR] --scope repo|local [--no-hook] [--remove] | plaz hook";

const HELP: &str = "\
build   write the vault of flowchart pages for the source tree
setup   build, then keep .nollm-wiki/ out of git and install the git hook (--remove: delete the map's pages instead)
hook    run by the git hook: refresh map/changes/ in the background (prints nothing)

--source DIR          the source tree (default .)
--vault DIR           build only: the vault (default <source>/.nollm-wiki, pages in its map/)
--scope repo|local    setup only, required unless --remove: ignore .nollm-wiki/ in .gitignore or in this clone's info/exclude
--no-hook             setup only: no git hook (removes plaz's line if present)
--remove              setup only: delete the map's own pages and plaz's hook line instead of building
--version             print the version
--help, -h, help      print this text";

/// The build's own stack: the flow walker recurses once per syntax tree
/// level. The OS reserves it lazily.
const STACK: usize = 512 << 20;

fn usage() -> ExitCode {
    eprintln!("{USAGE}");
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let setup = match args.next().as_deref().and_then(OsStr::to_str) {
        Some("build") => false,
        Some("setup") => true,
        Some("hook") => {
            // Exit 0 always: a hook must never fail or slow the git command.
            let _ = std::thread::Builder::new()
                .stack_size(STACK)
                .spawn(hook::run)
                .map(std::thread::JoinHandle::join);
            return ExitCode::SUCCESS;
        }
        Some("--help" | "-h" | "help") => {
            println!("{USAGE}\n\n{HELP}");
            return ExitCode::SUCCESS;
        }
        Some("--version") => {
            println!("plaz {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        _ => return usage(),
    };
    let (mut source, mut vault) = (PathBuf::from("."), None);
    let (mut scope, mut remove, mut no_hook) = (None, false, false);
    while let Some(flag) = args.next() {
        // `--source=DIR` needs a UTF-8 DIR; `--source DIR` takes any path.
        let Some(flag) = flag.to_str() else {
            return usage();
        };
        if matches!(flag, "--help" | "-h") {
            println!("{USAGE}\n\n{HELP}");
            return ExitCode::SUCCESS;
        }
        if setup && flag == "--remove" {
            remove = true;
            continue;
        }
        if setup && flag == "--no-hook" {
            no_hook = true;
            continue;
        }
        let (name, value) = match flag.split_once('=') {
            Some((name, v)) => (name, Some(v.into())),
            None => (flag, args.next()),
        };
        match (name, value) {
            ("--source", Some(v)) => source = v.into(),
            ("--vault", Some(v)) if !setup => vault = Some(PathBuf::from(v)),
            ("--scope", Some(v)) if setup => match v.to_str() {
                Some("repo") => scope = Some(Scope::Repo),
                Some("local") => scope = Some(Scope::Local),
                _ => return usage(),
            },
            _ => return usage(),
        }
    }
    if setup && scope.is_none() && !remove {
        return usage();
    }
    let vault = vault.unwrap_or_else(|| source.join(wiki_code::OUT_DIR));
    let run = move || -> Result<(), plaz::Error> {
        if setup && remove {
            let hook = hook::uninstall(&source)?;
            let n = setup::remove(&vault)?;
            println!("map: {} removed{}", n.removed, alone(n.left_alone));
            if let Some(h) = hook {
                print_hook(&h, false);
            }
            return Ok(());
        }
        let lock = plaz::write::lock(&vault)?;
        let n = plaz::build_locked(&source, &vault, &lock)?;
        println!(
            "map: {} written, {} unchanged, {} removed{}",
            n.written,
            n.unchanged,
            n.removed,
            alone(n.left_alone)
        );
        let Some(scope) = scope else {
            return Ok(());
        };
        let n = plaz::changes::refresh(&source, &vault, &lock)?;
        drop(lock);
        println!("changes: {} written, {} unchanged", n.written, n.unchanged);
        if let Some(file) = setup::ensure_ignored(&source, scope)? {
            println!("ignore: {}", file.display());
        }
        if no_hook {
            if let Some(h) = hook::uninstall(&source)? {
                print_hook(&h, false);
            }
        } else {
            let exe = std::env::current_exe().map_err(|e| plaz::Error::Io {
                path: PathBuf::from("plaz"),
                source: e,
            })?;
            print_hook(&hook::install(&source, &exe)?, true);
        }
        Ok(())
    };
    let done = std::thread::Builder::new()
        .stack_size(STACK)
        .spawn(run)
        .expect("a thread for the build")
        .join()
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("plaz: {e}");
            ExitCode::FAILURE
        }
    }
}

/// What `hook::install` (`add`) or `hook::uninstall` did.
fn print_hook(h: &Installed, add: bool) {
    match (h, add) {
        (Installed::Written(file), true) => println!("hook: {}", file.display()),
        (Installed::Written(file), false) => println!("hook: line removed from {}", file.display()),
        (Installed::HooksPath { dir, line }, _) => println!(
            "hook: core.hooksPath is set; {} {}/reference-transaction:\n{line}",
            if add {
                "add this line to"
            } else {
                "remove this line from"
            },
            dir.display()
        ),
        (Installed::Manual { file, why, line }, _) => println!(
            "hook: {} {why}; {} it:\n{line}",
            file.display(),
            if add {
                "add this line to"
            } else {
                "remove this line from"
            }
        ),
        (Installed::NotGit, _) => println!("not a git repository: no hook"),
        (Installed::NotTop, _) => println!("hook: source is not the repository top: no hook"),
    }
}

fn alone(n: usize) -> String {
    if n > 0 {
        format!(", {n} left alone")
    } else {
        String::new()
    }
}
