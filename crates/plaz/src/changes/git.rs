//! The commits the change pages compare and their trees.

use crate::Error;
use std::path::Path;
use std::process::{Command, Stdio};

/// The variables that point git at one repository (`git rev-parse
/// --local-env-vars`), as a hook inherits them; asked once.
fn local_vars() -> &'static [String] {
    static VARS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    VARS.get_or_init(|| {
        let out = Command::new("git")
            .args(["rev-parse", "--local-env-vars"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output();
        out.map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
    })
}

/// `git args` in `top`, the repository-local variables unset.
pub(super) fn command(top: &Path, args: &[&str]) -> Command {
    let mut c = Command::new("git");
    c.args(args).current_dir(top).stdin(Stdio::null());
    for k in local_vars() {
        c.env_remove(k);
    }
    c
}

/// Runs git in `top`, the repository-local variables unset: its
/// stdout trimmed, `None` when it fails or there is no git.
pub(crate) fn git(top: &Path, args: &[&str]) -> Option<String> {
    let out = command(top, args).stderr(Stdio::null()).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[derive(Debug)]
pub(crate) struct Bases {
    pub head: String,
    pub detached: bool,
    /// `None`: a root commit.
    pub parent: Option<String>,
    /// (shown, like `main`; the ref).
    pub default: Option<(String, String)>,
    pub on_default: bool,
    pub merge_base: Option<String>,
    /// A shallow clone: a missing parent or merge-base may be unfetched.
    pub shallow: bool,
}

/// The commits of `top` to compare; `Err(line)` when there is nothing to
/// compare at all. Default branch: `refs/remotes/origin/HEAD`'s target
/// (shown as its last segment), else `main`, else `master`. On it when
/// HEAD is that branch by name, or a branch at the same commit.
pub(crate) fn bases(top: &Path) -> Result<Bases, &'static str> {
    git(top, &["rev-parse", "--git-dir"]).ok_or("Not a git repository: nothing to compare.")?;
    let head = git(top, &["rev-parse", "--verify", "-q", "HEAD"])
        .ok_or("No commit yet: nothing to compare.")?;
    let sha = |r: &str| {
        git(
            top,
            &["rev-parse", "--verify", "-q", &format!("{r}^{{commit}}")],
        )
    };
    let branch = git(top, &["symbolic-ref", "-q", "HEAD"]);
    let default = git(top, &["symbolic-ref", "-q", "refs/remotes/origin/HEAD"])
        .map(|r| (r.rsplit('/').next().unwrap_or_default().to_string(), r))
        .or_else(|| {
            ["main", "master"].into_iter().find_map(|b| {
                let r = format!("refs/heads/{b}");
                sha(&r).map(|_| (b.to_string(), r))
            })
        });
    let on_default = default.as_ref().is_some_and(|(shown, r)| {
        branch.as_deref() == Some(format!("refs/heads/{shown}").as_str())
            || (branch.is_some() && sha(r).as_deref() == Some(head.as_str()))
    });
    let merge_base = (default.as_ref()).and_then(|(_, r)| git(top, &["merge-base", "HEAD", r]));
    Ok(Bases {
        detached: branch.is_none(),
        parent: sha("HEAD^"),
        head,
        default,
        on_default,
        merge_base,
        shallow: git(top, &["rev-parse", "--is-shallow-repository"]).as_deref() == Some("true"),
    })
}

/// `git archive <sha>` (of `top` and below) unpacked by `tar -x` into a new
/// temporary directory.
pub(crate) fn tree(top: &Path, sha: &str) -> Result<tempfile::TempDir, Error> {
    let io = |source| Error::Io {
        path: top.to_path_buf(),
        source,
    };
    let dir = tempfile::tempdir().map_err(io)?;
    let mut archive = command(top, &["archive", sha])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(io)?;
    let untar = Command::new("tar")
        .arg("-x")
        .arg("-C")
        .arg(dir.path())
        .stdin(archive.stdout.take().expect("piped"))
        .stderr(Stdio::null())
        .status();
    let archived = archive.wait();
    match (archived, untar) {
        (Ok(a), Ok(t)) if a.success() && t.success() => Ok(dir),
        (Err(e), _) | (_, Err(e)) => Err(io(e)),
        _ => Err(io(std::io::Error::other(format!(
            "git archive {sha} | tar -x failed"
        )))),
    }
}
