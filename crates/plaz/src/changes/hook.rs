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
/// as '\''). On `committed` only, it starts `plaz hook` in the background
/// with all three streams on /dev/null (so git does not wait), does nothing
/// when the binary is gone, and never exits the script.
pub fn hook_line(exe: &Path) -> String {
    let exe = format!("'{}'", exe.to_string_lossy().replace('\'', r"'\''"));
    format!(
        "[ \"$1\" = committed ] && [ -x {exe} ] && {exe} hook </dev/null >/dev/null 2>&1 & {MARK}"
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
    NotGit,
    /// The source is below the repository's top: its vault is not the one
    /// the hook refreshes.
    NotTop,
}

/// The hook file of the repository at `source`, or why there is none to
/// write (`HooksPath` carrying `line`).
fn hook_file(source: &Path, line: String) -> Result<PathBuf, Installed> {
    let top = git(source, &["rev-parse", "--show-toplevel"]).ok_or(Installed::NotGit)?;
    if std::fs::canonicalize(source).ok() != Some(PathBuf::from(top)) {
        return Err(Installed::NotTop);
    }
    if let Some(dir) = git(source, &["config", "--path", "core.hooksPath"]) {
        let dir = source.join(dir);
        return Err(Installed::HooksPath { dir, line });
    }
    let common = git(source, &["rev-parse", "--git-common-dir"]).ok_or(Installed::NotGit)?;
    Ok(source.join(common).join("hooks/reference-transaction"))
}

fn is_ours(line: &str) -> bool {
    line.trim_end().ends_with(MARK)
}

/// `text` without plaz's lines, then with `line` where the first of them
/// stood, else right after the `#!` line, else first.
fn edited(text: &str, line: Option<&str>) -> String {
    let mut out = String::new();
    let mut line = line.map(|l| format!("{l}\n"));
    for l in text.split_inclusive('\n') {
        if is_ours(l) {
            out.push_str(&line.take().unwrap_or_default());
        } else {
            out.push_str(l);
        }
    }
    if let Some(line) = line {
        let at = if out.starts_with("#!") {
            if !out.contains('\n') {
                out.push('\n');
            }
            out.find('\n').map_or(0, |i| i + 1)
        } else {
            0
        };
        out.insert_str(at, &line);
    }
    out
}

fn read(file: &Path) -> Result<Option<String>, Error> {
    match std::fs::read_to_string(file) {
        Ok(t) => Ok(Some(t)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(io(file)(e)),
    }
}

/// Puts plaz's line for `exe` into the `reference-transaction` hook of the
/// repository whose top is `source`: a new file (`#!/bin/sh`, mode 0o755),
/// or an existing one with the line after its `#!` line (an old plaz line
/// replaced where it stands) and `u+x`. Writes nothing when
/// `core.hooksPath` is set.
pub fn install(source: &Path, exe: &Path) -> Result<Installed, Error> {
    let line = hook_line(exe);
    let file = match hook_file(source, line.clone()) {
        Ok(f) => f,
        Err(other) => return Ok(other),
    };
    let old = read(&file)?;
    let new = edited(old.as_deref().unwrap_or("#!/bin/sh\n"), Some(&line));
    if old.as_ref() != Some(&new) {
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir).map_err(io(dir))?;
        }
        std::fs::write(&file, &new).map_err(io(&file))?;
    }
    let mut perm = std::fs::metadata(&file).map_err(io(&file))?.permissions();
    let mode = if old.is_some() {
        perm.mode() | 0o100
    } else {
        0o755
    };
    if perm.mode() & 0o7777 != mode & 0o7777 {
        perm.set_mode(mode);
        std::fs::set_permissions(&file, perm).map_err(io(&file))?;
    }
    Ok(Installed::Written(file))
}

/// Removes plaz's lines from the hook file; a file left with only
/// `#!/bin/sh` and blank lines is deleted. `HooksPath`: the line found
/// there, for the user to remove. `None` when there was nothing to remove.
pub fn uninstall(source: &Path) -> Result<Option<Installed>, Error> {
    let file = match hook_file(source, String::new()) {
        Ok(f) => f,
        Err(Installed::HooksPath { dir, .. }) => {
            let text = read(&dir.join("reference-transaction"))?.unwrap_or_default();
            let line = text.lines().find(|l| is_ours(l)).map(str::to_string);
            return Ok(line.map(|line| Installed::HooksPath { dir, line }));
        }
        Err(_) => return Ok(None),
    };
    let Some(old) = read(&file)? else {
        return Ok(None);
    };
    let new = edited(&old, None);
    if new == old {
        return Ok(None);
    }
    if new
        .strip_prefix("#!/bin/sh")
        .is_some_and(|r| r.trim().is_empty())
    {
        std::fs::remove_file(&file).map_err(io(&file))?;
    } else {
        std::fs::write(&file, new).map_err(io(&file))?;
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
    let b = bases(&top);
    let now = [Which::LastCommit, Which::ThisBranch].map(|w| Some(state_line(&b, w)));
    if state_lines(&vault) != now {
        super::refresh(&top, &vault, &lock)?;
    }
    Ok(())
}
