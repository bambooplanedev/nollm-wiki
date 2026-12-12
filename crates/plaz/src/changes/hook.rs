//! The `reference-transaction` git hook that keeps the change pages fresh.

use super::git::{bases, git};
use super::page::{state_line, Which};
use crate::write::{self, io};
use crate::Error;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// The marker that ends plaz's line in a hook file.
pub const MARK: &str = "# plaz: map/changes";

/// plaz's line for the binary at `exe` (absolute), shell-quoted ('…', a '
/// as '\''). On `committed` only, it starts `plaz hook` in the background,
/// the whole list with all three streams on /dev/null (so git, which waits
/// for the hook's stdout and stderr to close, does not wait), in a subshell
/// so it is no child of the script (a `wait` there does not wait for it),
/// does nothing when the binary is gone, and never exits the script.
pub fn hook_line(exe: &Path) -> String {
    let exe = format!("'{}'", exe.to_string_lossy().replace('\'', r"'\''"));
    format!(
        "( {{ [ \"$1\" = committed ] && [ -x {exe} ] && {exe} hook; }} </dev/null >/dev/null 2>&1 & ) {MARK}"
    )
}

#[derive(Debug, PartialEq, Eq)]
pub enum Installed {
    /// The hook file written.
    Written(PathBuf),
    /// `core.hooksPath` is set: `line` is for the user to add (or remove)
    /// in `<dir>/reference-transaction`.
    HooksPath {
        dir: PathBuf,
        line: String,
    },
    /// The hook file exists but plaz does not edit it (`why`, like "is a
    /// symlink"): `line` is for the user to add (or remove).
    Manual {
        file: PathBuf,
        why: &'static str,
        line: String,
    },
    NotGit,
    /// The source is below the repository's top: its vault is not the one
    /// the hook refreshes.
    NotTop,
}

/// What plaz writes into a new hook file before its line.
const NEW: &str = "#!/bin/sh\n";

/// Why plaz leaves a hook file to the user whose hooks folder resolves
/// outside the git directory (a symlink into the work tree, say).
const LINKED_OUT: &str = "is in a hooks folder outside the git directory";

/// The hook file of the repository at `source`, or why there is none to
/// write (`HooksPath` and `Manual` carrying `line`).
fn hook_file(source: &Path, line: String) -> Result<PathBuf, Installed> {
    let top = git(source, &["rev-parse", "--show-toplevel"]).ok_or(Installed::NotGit)?;
    if std::fs::canonicalize(source).ok() != Some(PathBuf::from(top)) {
        return Err(Installed::NotTop);
    }
    if let Some(dir) = git(source, &["config", "--path", "core.hooksPath"]) {
        let dir = source.join(dir);
        return Err(Installed::HooksPath { dir, line });
    }
    let common =
        source.join(git(source, &["rev-parse", "--git-common-dir"]).ok_or(Installed::NotGit)?);
    let hooks = common.join("hooks");
    let file = hooks.join("reference-transaction");
    // absent: plaz creates it inside `common`; a dangling link: outside
    let inside = match std::fs::canonicalize(&hooks) {
        Ok(h) => std::fs::canonicalize(&common).is_ok_and(|c| h.starts_with(c)),
        Err(_) => !std::fs::symlink_metadata(&hooks).is_ok_and(|m| m.file_type().is_symlink()),
    };
    if !inside {
        return Err(Installed::Manual {
            file,
            why: LINKED_OUT,
            line,
        });
    }
    Ok(file)
}

/// A script with no `#!` line, or one naming a POSIX-like shell, directly
/// or through `env`.
fn is_shell(text: &str) -> bool {
    let Some(first) = text.lines().next().and_then(|l| l.strip_prefix("#!")) else {
        return true;
    };
    let name = |w: &str| w.rsplit('/').next().unwrap_or(w).to_string();
    let mut words = first.split_whitespace();
    let mut prog = words.next().map(name);
    if prog.as_deref() == Some("env") {
        prog = words.find(|w| !w.starts_with('-')).map(name);
    }
    prog.is_some_and(|p| ["sh", "bash", "dash", "zsh", "ksh"].contains(&p.as_str()))
}

/// The text of the hook file (`None`: absent), or why plaz leaves it to
/// the user: a symlink (it may point into a tracked file), not UTF-8, or
/// not a shell script (the line would break it).
fn editable(file: &Path) -> Result<Result<Option<String>, &'static str>, Error> {
    match std::fs::symlink_metadata(file) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Ok(None)),
        Err(e) => return Err(io(file)(e)),
        Ok(m) if m.file_type().is_symlink() => return Ok(Err("is a symlink")),
        Ok(_) => {}
    }
    let bytes = std::fs::read(file).map_err(io(file))?;
    let Ok(text) = String::from_utf8(bytes) else {
        return Ok(Err("is not UTF-8"));
    };
    if !is_shell(&text) {
        return Ok(Err("is not a sh script"));
    }
    Ok(Ok(Some(text)))
}

fn is_ours(line: &str) -> bool {
    line.trim_end().ends_with(MARK)
}

/// `text` without plaz's lines, then with `line` where the first of them
/// stood, else right after the `#!` line, else first. Removing gives back
/// exactly the bytes adding put in: after a `#!` line with no newline the
/// line goes in as `\n` + line.
fn edited(text: &str, mut line: Option<&str>) -> String {
    let mut out = String::new();
    for l in text.split_inclusive('\n') {
        if !is_ours(l) {
            out.push_str(l);
        } else if let Some(new) = line.take() {
            out.push_str(new);
            if l.ends_with('\n') {
                out.push('\n');
            }
        } else if !l.ends_with('\n') && out.ends_with('\n') {
            out.pop();
        }
    }
    if let Some(line) = line {
        match (out.starts_with("#!"), out.find('\n')) {
            (true, Some(i)) => out.insert_str(i + 1, &format!("{line}\n")),
            (true, None) => out.push_str(&format!("\n{line}")),
            (false, _) => out.insert_str(0, &format!("{line}\n")),
        }
    }
    out
}

/// Writes `text` to `file` through a temporary file in its directory
/// renamed over it, so a running git never executes half a hook; `mode`
/// set before the rename.
fn replace(file: &Path, text: &str, mode: u32) -> Result<(), Error> {
    let tmp = file.with_file_name(".reference-transaction.plaz-tmp");
    std::fs::write(&tmp, text).map_err(io(&tmp))?;
    std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(mode)).map_err(io(&tmp))?;
    std::fs::rename(&tmp, file).map_err(io(file))
}

fn mode(file: &Path) -> Result<u32, Error> {
    Ok(std::fs::metadata(file)
        .map_err(io(file))?
        .permissions()
        .mode()
        & 0o7777)
}

/// Puts plaz's line for `exe` into the `reference-transaction` hook of the
/// repository whose top is `source`: a new file (`#!/bin/sh`, mode 0o755),
/// or an existing shell script with the line after its `#!` line (an old
/// plaz line replaced where it stands). Writes nothing when
/// `core.hooksPath` is set or the file is not `editable`.
pub fn install(source: &Path, exe: &Path) -> Result<Installed, Error> {
    let line = hook_line(exe);
    let file = match hook_file(source, line.clone()) {
        Ok(f) => f,
        Err(other) => return Ok(other),
    };
    match editable(&file)? {
        Err(why) => Ok(Installed::Manual { file, why, line }),
        Ok(None) => {
            if let Some(dir) = file.parent() {
                std::fs::create_dir_all(dir).map_err(io(dir))?;
            }
            replace(&file, &edited(NEW, Some(&line)), 0o755)?;
            Ok(Installed::Written(file))
        }
        // a hook the user turned off stays off: install never touches it
        Ok(Some(_)) if mode(&file)? & 0o100 == 0 => Ok(Installed::Manual {
            file,
            why: "is not executable",
            line,
        }),
        Ok(Some(old)) => {
            let new = edited(&old, Some(&line));
            if new != old {
                replace(&file, &new, mode(&file)?)?;
            }
            Ok(Installed::Written(file))
        }
    }
}

/// Removes plaz's lines from the hook file; a file left as plaz creates it
/// (`#!/bin/sh` alone) is deleted. `HooksPath` or `Manual`: the line found
/// there, for the user to remove. `None` when there was nothing to remove.
pub fn uninstall(source: &Path) -> Result<Option<Installed>, Error> {
    let ours = |path: &Path| {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        text.lines().find(|l| is_ours(l)).map(str::to_string)
    };
    let file = match hook_file(source, String::new()) {
        Ok(f) => f,
        Err(Installed::HooksPath { dir, .. }) => {
            let line = ours(&dir.join("reference-transaction"));
            return Ok(line.map(|line| Installed::HooksPath { dir, line }));
        }
        Err(Installed::Manual { file, why, .. }) => {
            return Ok(ours(&file).map(|line| Installed::Manual { file, why, line }));
        }
        Err(_) => return Ok(None),
    };
    let old = match editable(&file)? {
        Ok(Some(old)) => old,
        Ok(None) => return Ok(None),
        Err(why) => return Ok(ours(&file).map(|line| Installed::Manual { file, why, line })),
    };
    let new = edited(&old, None);
    if new == old {
        return Ok(None);
    }
    if new == NEW {
        std::fs::remove_file(&file).map_err(io(&file))?;
    } else {
        replace(&file, &new, mode(&file)?)?;
    }
    Ok(Some(Installed::Written(file)))
}

/// The state line (under the title) of each change page of `vault`.
fn state_lines(vault: &Path) -> Vec<Option<String>> {
    crate::names::CHANGES
        .iter()
        .map(|id| {
            let page = std::fs::read_to_string(vault.join(format!("{id}.md"))).ok()?;
            let mut lines = page.lines().skip_while(|l| !l.starts_with("# "));
            lines.nth(1).map(str::to_string)
        })
        .collect()
}

/// `plaz hook`: the repository top from the inherited environment (as git
/// hands it to a hook), the vault `<top>/.nollm-wiki`; nothing without its
/// `map/`. Takes the queue lock without waiting (held: a queued run will see
/// this state), then the writer lock, releases the queue lock, and
/// refreshes unless both pages already name the current state.
pub fn run() -> Result<(), Error> {
    let out = std::process::Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .map_err(io(Path::new("git")))?;
    let top = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
    let vault = top.join(wiki_code::OUT_DIR);
    if !out.status.success() || !vault.join("map").is_dir() {
        return Ok(());
    }
    let path = vault.join(".plaz-queue.lock");
    let queue = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .map_err(io(&path))?;
    match queue.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => return Ok(()),
        Err(std::fs::TryLockError::Error(e)) => return Err(io(&path)(e)),
    }
    let lock = write::lock(&vault)?;
    drop(queue);
    // `plaz setup --remove` may have run while this hook waited for the lock.
    if !vault.join("map").is_dir() {
        return Ok(());
    }
    let b = bases(&top);
    let now = [Which::LastCommit, Which::ThisBranch].map(|w| Some(state_line(&b, w)));
    if state_lines(&vault) != now {
        super::refresh(&top, &vault, &lock)?;
    }
    Ok(())
}
