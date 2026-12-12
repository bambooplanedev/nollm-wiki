mod common;

use plaz::changes::hook::{hook_line, MARK};
use std::path::Path;
use std::process::{Command, Output};

fn plaz(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_plaz"))
        .args(["setup", "--source"])
        .arg(dir)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap()
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn project() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    common::write_files(
        d.path(),
        &[("src/a.rs", "pub fn f(x: u8) { if x > 1 {} }\n")],
    );
    d
}

fn git_init(dir: &Path) {
    let ok = Command::new("git")
        .args(["init", "-q"])
        .arg(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .status()
        .unwrap()
        .success();
    assert!(ok);
}

fn read(path: impl AsRef<Path>) -> String {
    std::fs::read_to_string(path).unwrap()
}

#[test]
fn setup_repo_builds_the_map_and_ignores_the_folder() {
    let d = project();
    let o = plaz(d.path(), &["--scope", "repo"]);
    assert_eq!(o.status.code(), Some(0));
    assert!(d.path().join(".nollm-wiki/map/src/a_rs.md").is_file());
    assert_eq!(read(d.path().join(".gitignore")), ".nollm-wiki/\n");
}

#[test]
fn setup_adds_the_line_once() {
    let d = project();
    plaz(d.path(), &["--scope", "repo"]);
    plaz(d.path(), &["--scope", "repo"]);
    assert_eq!(read(d.path().join(".gitignore")), ".nollm-wiki/\n");

    let d = project();
    std::fs::write(d.path().join(".gitignore"), "target").unwrap();
    plaz(d.path(), &["--scope", "repo"]);
    assert_eq!(read(d.path().join(".gitignore")), "target\n.nollm-wiki/\n");
}

#[test]
fn setup_local_writes_the_exclude_file() {
    let d = project();
    git_init(d.path());
    let o = plaz(d.path(), &["--scope", "local"]);
    assert_eq!(o.status.code(), Some(0));
    assert!(read(d.path().join(".git/info/exclude")).ends_with(".nollm-wiki/\n"));
    assert!(!d.path().join(".gitignore").exists());

    // a line in the other file counts, and a second run adds nothing
    let before = read(d.path().join(".git/info/exclude"));
    plaz(d.path(), &["--scope", "local"]);
    assert_eq!(read(d.path().join(".git/info/exclude")), before);

    let d = project();
    git_init(d.path());
    std::fs::write(d.path().join(".gitignore"), " .nollm-wiki/ \n").unwrap();
    let before = read(d.path().join(".git/info/exclude"));
    plaz(d.path(), &["--scope", "local"]);
    assert_eq!(read(d.path().join(".git/info/exclude")), before);

    // and the other way round: repo scope sees a line in the exclude file
    let d = project();
    git_init(d.path());
    plaz(d.path(), &["--scope", "local"]);
    plaz(d.path(), &["--scope", "repo"]);
    assert!(!d.path().join(".gitignore").exists());
}

#[test]
fn setup_local_outside_git_says_so() {
    let d = project();
    let o = plaz(d.path(), &["--scope", "local"]);
    assert_eq!(o.status.code(), Some(0));
    assert!(stdout(&o).contains("not a git repository: nothing to exclude"));
    assert!(d.path().join(".nollm-wiki/map/src/a_rs.md").is_file());
    assert!(!d.path().join(".gitignore").exists());
}

#[test]
fn setup_without_scope_is_a_usage_error() {
    let d = project();
    for args in [&[][..], &["--scope", "world"], &["--scope"], &["--bogus"]] {
        let o = plaz(d.path(), args);
        assert_eq!(o.status.code(), Some(2), "{args:?}");
        assert!(String::from_utf8_lossy(&o.stderr).starts_with("usage: plaz"));
    }
    assert!(!d.path().join(".nollm-wiki").exists());
    assert!(!d.path().join(".gitignore").exists());
}

#[test]
fn remove_takes_only_the_maps_pages() {
    let d = project();
    let o = plaz(d.path(), &["--scope", "repo"]);
    // the map's pages and the change pages, each line's first count
    let written: usize = stdout(&o)
        .lines()
        .take(2)
        .map(|l| {
            l.split_whitespace()
                .nth(1)
                .unwrap()
                .parse::<usize>()
                .unwrap()
        })
        .sum();
    let out = d.path().join(".nollm-wiki");
    let foreign = [
        ("map/note.md", "hand-written\n"),
        (
            "map/old.md",
            "---\ntags: [\"logic-map\"]\nkind: map\n---\nold\n",
        ),
        ("index.md", "# index\n"),
    ];
    common::write_files(&out, &foreign);
    common::write_files(
        &out,
        &[(
            "map/changes/last-commit.md",
            "---\ntags: [\"plaz\"]\nkind: changes\n---\nx\n",
        )],
    );

    assert!(out.join("map/index.md").is_file());
    let o = plaz(d.path(), &["--remove"]);
    assert_eq!(o.status.code(), Some(0));
    assert!(!out.join("map/index.md").exists());
    // `write` counts a foreign file as left alone only where it would
    // overwrite one; with no pages to write it skips them silently.
    assert_eq!(stdout(&o), format!("map: {written} removed\n"));
    assert!(!out.join("map/changes").exists());
    for (path, text) in foreign {
        assert_eq!(read(out.join(path)), text);
    }
    assert!(!out.join("map/src").exists());
    assert_eq!(read(d.path().join(".gitignore")), ".nollm-wiki/\n");

    // with nothing else in map/, the folder goes too
    std::fs::remove_file(out.join("map/note.md")).unwrap();
    std::fs::remove_file(out.join("map/old.md")).unwrap();
    plaz(d.path(), &["--scope", "repo"]);
    plaz(d.path(), &["--remove"]);
    assert!(!out.join("map").exists());
    assert!(out.join("index.md").is_file());
}

#[test]
fn remove_with_nothing_built_is_fine() {
    let d = project();
    let o = plaz(d.path(), &["--remove"]);
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(stdout(&o), "map: 0 removed\n");
    assert!(!d.path().join(".nollm-wiki").exists());
}

fn bin() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_plaz"))
}

/// `project()` as a git repository on `main` with one commit.
fn committed() -> tempfile::TempDir {
    let d = project();
    common::git(d.path(), &["init", "-q", "-b", "main"]);
    common::commit(d.path(), "one");
    d
}

fn hook_file(d: &Path) -> std::path::PathBuf {
    d.join(".git/hooks/reference-transaction")
}

/// An executable hook file, as git hooks are.
fn put(file: &Path, text: impl AsRef<[u8]>) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::write(file, text).unwrap();
    std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn mode(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn the_hook_line_quotes_the_binary() {
    assert_eq!(
        hook_line(Path::new("/a b/it's/plaz")),
        "( { [ \"$1\" = committed ] && [ -x '/a b/it'\\''s/plaz' ] && '/a b/it'\\''s/plaz' hook; } </dev/null >/dev/null 2>&1 & ) # plaz: map/changes"
    );
    assert!(hook_line(bin()).ends_with(MARK));
}

#[test]
fn the_hook_line_runs_plaz_only_on_committed_and_keeps_the_users_lines() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("a b/it's");
    std::fs::create_dir_all(&dir).unwrap();
    let exe = dir.join("plaz");
    let ran = d.path().join("ran");
    std::fs::write(
        &exe,
        format!("#!/bin/sh\necho \"$1\" > '{}'\n", ran.display()),
    )
    .unwrap();
    std::fs::set_permissions(&exe, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let script = d.path().join("hook");
    let sh = |text: String, state: &str| {
        std::fs::write(&script, text).unwrap();
        Command::new("sh").arg(&script).arg(state).output().unwrap()
    };

    // the user's lines after it run and give the status
    let o = sh(
        format!("{}\necho after\nfalse\n", hook_line(&exe)),
        "prepared",
    );
    assert_eq!((stdout(&o).as_str(), o.status.code()), ("after\n", Some(1)));
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(!ran.exists(), "plaz ran on `prepared`");

    let o = sh(format!("{}\nexit 0\n", hook_line(&exe)), "committed");
    assert_eq!(
        (o.stdout.len(), o.stderr.len(), o.status.code()),
        (0, 0, Some(0))
    );
    let start = std::time::Instant::now();
    while !ran.exists() {
        assert!(start.elapsed().as_secs() < 10, "plaz never ran");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    // read the `hook` argument once the writer is done
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert_eq!(read(&ran), "hook\n");

    // the binary gone: nothing, status 0
    let gone = sh(
        format!("{}\n", hook_line(&d.path().join("none/plaz"))),
        "committed",
    );
    assert_eq!(
        (gone.stdout.len(), gone.stderr.len(), gone.status.code()),
        (0, 0, Some(0))
    );
}

#[test]
fn setup_installs_the_hook_and_writes_the_change_pages() {
    let d = committed();
    let o = plaz(d.path(), &["--scope", "local"]);
    assert_eq!(o.status.code(), Some(0), "{o:?}");
    let file = hook_file(d.path());
    assert_eq!(read(&file), format!("#!/bin/sh\n{}\n", hook_line(bin())));
    assert_eq!(mode(&file), 0o755);
    let out = stdout(&o);
    let lines: Vec<&str> = out.lines().collect();
    assert!(lines[0].starts_with("map: "), "{out}");
    assert_eq!(lines[1], "changes: 2 written, 0 unchanged", "{out}");
    let canonical = std::fs::canonicalize(&file).unwrap();
    assert!(
        lines.contains(&format!("hook: {}", file.display()).as_str())
            || lines.contains(&format!("hook: {}", canonical.display()).as_str()),
        "{out}"
    );
    let page = read(d.path().join(".nollm-wiki/map/changes/last-commit.md"));
    let head = common::git(d.path(), &["rev-parse", "--short=7", "HEAD"]);
    assert_eq!(
        common::state(&page),
        format!("Root commit {head}: nothing to compare.")
    );

    // a second setup leaves the file as it is
    let o = plaz(d.path(), &["--scope", "local"]);
    assert_eq!(read(&file), format!("#!/bin/sh\n{}\n", hook_line(bin())));
    assert!(stdout(&o).contains("\nchanges: 0 written, 2 unchanged\n"));
}

#[test]
fn an_existing_hook_gets_the_line_after_its_shebang_and_its_bytes_back() {
    let d = committed();
    let file = hook_file(d.path());
    let old = "#!/bin/bash\necho hi\nexit 0";
    put(&file, old);
    std::fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    plaz(d.path(), &["--scope", "local"]);
    let with = format!("#!/bin/bash\n{}\necho hi\nexit 0", hook_line(bin()));
    assert_eq!(read(&file), with);
    assert_eq!(mode(&file), 0o700);
    plaz(d.path(), &["--scope", "local"]);
    assert_eq!(read(&file), with);

    // an old line of another binary, of the old form too, is replaced where it stands
    let other = "[ \"$1\" = committed ] && [ -x '/old/plaz' ] && '/old/plaz' hook </dev/null >/dev/null 2>&1 & # plaz: map/changes";
    put(&file, format!("#!/bin/bash\necho hi\n{other}\nexit 0"));
    plaz(d.path(), &["--scope", "local"]);
    assert_eq!(
        read(&file),
        format!("#!/bin/bash\necho hi\n{}\nexit 0", hook_line(bin()))
    );

    let o = plaz(d.path(), &["--remove"]);
    assert_eq!(o.status.code(), Some(0));
    assert!(stdout(&o).contains("hook: "), "{}", stdout(&o));
    assert_eq!(read(&file), "#!/bin/bash\necho hi\nexit 0");

    // no shebang: the line goes first
    put(&file, "echo hi\n");
    plaz(d.path(), &["--scope", "local"]);
    assert_eq!(read(&file), format!("{}\necho hi\n", hook_line(bin())));
}

#[test]
fn hooks_path_is_never_written() {
    let d = committed();
    common::git(d.path(), &["config", "core.hooksPath", ".githooks"]);
    std::fs::create_dir(d.path().join(".githooks")).unwrap();
    let o = plaz(d.path(), &["--scope", "local"]);
    assert_eq!(o.status.code(), Some(0));
    let dir = d.path().join(".githooks");
    assert!(
        stdout(&o).contains(&format!(
            "hook: core.hooksPath is set; add this line to {}/reference-transaction:\n{}\n",
            dir.display(),
            hook_line(bin())
        )),
        "{}",
        stdout(&o)
    );
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
    assert!(!hook_file(d.path()).exists());
    // removal names the line only when the file holds it
    let o = plaz(d.path(), &["--remove"]);
    assert!(!stdout(&o).contains("hook"), "{}", stdout(&o));
    std::fs::write(
        dir.join("reference-transaction"),
        format!("#!/bin/sh\n{}\n", hook_line(bin())),
    )
    .unwrap();
    let o = plaz(d.path(), &["--remove"]);
    assert!(
        stdout(&o).contains(&format!(
            "hook: core.hooksPath is set; remove this line from {}/reference-transaction:\n{}\n",
            dir.display(),
            hook_line(bin())
        )),
        "{}",
        stdout(&o)
    );
}

#[test]
fn no_hook_installs_nothing_and_removes_an_old_line() {
    let d = committed();
    let o = plaz(d.path(), &["--scope", "local", "--no-hook"]);
    assert_eq!(o.status.code(), Some(0));
    assert!(!hook_file(d.path()).exists());
    assert!(!stdout(&o).contains("hook"), "{}", stdout(&o));
    assert!(d
        .path()
        .join(".nollm-wiki/map/changes/last-commit.md")
        .is_file());

    plaz(d.path(), &["--scope", "local"]);
    assert!(hook_file(d.path()).exists());
    let o = plaz(d.path(), &["--scope", "local", "--no-hook"]);
    assert_eq!(o.status.code(), Some(0));
    assert!(
        !hook_file(d.path()).exists(),
        "the file held only plaz's line"
    );
    assert!(stdout(&o).contains("hook: "), "{}", stdout(&o));

    // --no-hook is accepted, and ignored, with --remove
    plaz(d.path(), &["--scope", "local"]);
    let o = plaz(d.path(), &["--remove", "--no-hook"]);
    assert_eq!(o.status.code(), Some(0));
    assert!(!hook_file(d.path()).exists());
    assert!(!d.path().join(".nollm-wiki/map").exists());
    // nothing left to remove: one line
    let o = plaz(d.path(), &["--remove"]);
    assert_eq!(stdout(&o), "map: 0 removed\n");
}

#[test]
fn hook_needs_the_repository_top_and_a_repository() {
    let d = committed();
    let o = plaz(&d.path().join("src"), &["--scope", "local"]);
    assert_eq!(o.status.code(), Some(0));
    assert!(
        stdout(&o).contains("hook: source is not the repository top: no hook\n"),
        "{}",
        stdout(&o)
    );
    assert!(!hook_file(d.path()).exists());

    let d = project();
    let o = plaz(d.path(), &["--scope", "repo"]);
    assert!(
        stdout(&o).contains("not a git repository: no hook\n"),
        "{}",
        stdout(&o)
    );
}

/// The ways an existing hook file is not written: what setup prints.
fn not_written(d: &Path, why: &str) -> String {
    format!(
        "hook: {} {why}; add this line to it:\n{}\n",
        hook_file(d).display(),
        hook_line(bin())
    )
}

#[test]
fn a_hook_in_another_language_is_not_written() {
    let d = committed();
    let file = hook_file(d.path());
    let python = "#!/usr/bin/env python3\nprint('hi')\n";
    std::fs::write(&file, python).unwrap();
    let o = plaz(d.path(), &["--scope", "local"]);
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(read(&file), python);
    assert!(
        stdout(&o).contains(&not_written(d.path(), "is not a sh script")),
        "{}",
        stdout(&o)
    );

    // shells, directly or through env, get the line
    for shebang in [
        "#!/usr/bin/env bash",
        "#!/bin/zsh -e",
        "#!/bin/dash",
        "#!/usr/bin/ksh",
        "#!/usr/bin/env -S sh -e",
    ] {
        put(&file, format!("{shebang}\necho hi\n"));
        plaz(d.path(), &["--scope", "local"]);
        assert_eq!(
            read(&file),
            format!("{shebang}\n{}\necho hi\n", hook_line(bin())),
            "{shebang}"
        );
    }
}

#[test]
fn a_hook_that_is_not_executable_is_not_written() {
    use std::os::unix::fs::PermissionsExt;
    let d = committed();
    let file = hook_file(d.path());
    let text = "#!/bin/sh\necho hi\n";
    std::fs::write(&file, text).unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
    let o = plaz(d.path(), &["--scope", "local"]);
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(read(&file), text);
    assert_eq!(mode(&file), 0o644);
    assert!(
        stdout(&o).contains(&not_written(d.path(), "is not executable")),
        "{}",
        stdout(&o)
    );
}

#[test]
fn a_symlinked_hook_is_not_written() {
    let d = committed();
    let target = d.path().join("scripts/rt");
    common::write_files(d.path(), &[("scripts/rt", "#!/bin/sh\necho hi\n")]);
    std::os::unix::fs::symlink(&target, hook_file(d.path())).unwrap();
    let o = plaz(d.path(), &["--scope", "local"]);
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(read(&target), "#!/bin/sh\necho hi\n");
    assert!(
        stdout(&o).contains(&not_written(d.path(), "is a symlink")),
        "{}",
        stdout(&o)
    );
    let o = plaz(d.path(), &["--remove"]);
    assert!(!stdout(&o).contains("hook"), "{}", stdout(&o));
    assert_eq!(read(&target), "#!/bin/sh\necho hi\n");
}

#[test]
fn a_hook_that_is_not_utf8_is_not_written() {
    let d = committed();
    let file = hook_file(d.path());
    std::fs::write(&file, b"#!/bin/sh\necho \xff\n").unwrap();
    let o = plaz(d.path(), &["--scope", "local"]);
    assert_eq!(o.status.code(), Some(0), "{o:?}");
    assert_eq!(std::fs::read(&file).unwrap(), b"#!/bin/sh\necho \xff\n");
    assert!(
        stdout(&o).contains(&not_written(d.path(), "is not UTF-8")),
        "{}",
        stdout(&o)
    );
    assert_eq!(plaz(d.path(), &["--remove"]).status.code(), Some(0));
}

#[test]
fn a_shebang_without_newline_comes_back_byte_exact() {
    use std::os::unix::fs::MetadataExt;
    let d = committed();
    let file = hook_file(d.path());
    // (a file of exactly "#!/bin/sh\n" is what plaz creates: it is deleted)
    for old in ["#!/bin/bash", "#!/bin/sh", "#!/bin/sh\necho hi"] {
        put(&file, old);
        let inode = std::fs::metadata(&file).unwrap().ino();
        plaz(d.path(), &["--scope", "local"]);
        assert!(read(&file).contains(&hook_line(bin())), "{old:?}");
        // written through a renamed temporary file, none left behind
        assert_ne!(std::fs::metadata(&file).unwrap().ino(), inode);
        let names: Vec<_> = std::fs::read_dir(file.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|n| n.contains("reference-transaction"))
            .collect();
        assert_eq!(names, ["reference-transaction"]);
        plaz(d.path(), &["--remove"]);
        assert_eq!(read(&file), old, "{old:?}");
    }
}

#[test]
fn removing_takes_plazs_line_out_of_a_disabled_hook_too() {
    use std::os::unix::fs::PermissionsExt;
    let off =
        |f: &Path| std::fs::set_permissions(f, std::fs::Permissions::from_mode(0o644)).unwrap();
    for args in [&["--remove"][..], &["--scope", "local", "--no-hook"][..]] {
        // the user's file: bytes come back, mode stays off
        let d = committed();
        let file = hook_file(d.path());
        let old = "#!/bin/sh\necho hi\n";
        put(&file, old);
        plaz(d.path(), &["--scope", "local"]);
        off(&file);
        let o = plaz(d.path(), args);
        assert_eq!(o.status.code(), Some(0));
        assert_eq!(read(&file), old, "{args:?}");
        assert_eq!(mode(&file), 0o644, "{args:?}");
        assert!(stdout(&o).contains("hook: "), "{}", stdout(&o));

        // plaz's own file: deleted
        let d = committed();
        let file = hook_file(d.path());
        plaz(d.path(), &["--scope", "local"]);
        off(&file);
        plaz(d.path(), args);
        assert!(!file.exists(), "{args:?}");
    }
}

#[test]
fn a_hooks_folder_linked_into_the_work_tree_is_not_written() {
    let d = committed();
    let shared = d.path().join("tools/hooks");
    std::fs::create_dir_all(&shared).unwrap();
    std::fs::remove_dir_all(d.path().join(".git/hooks")).unwrap();
    std::os::unix::fs::symlink("../tools/hooks", d.path().join(".git/hooks")).unwrap();
    let why = "is in a hooks folder outside the git directory";
    let o = plaz(d.path(), &["--scope", "local"]);
    assert_eq!(o.status.code(), Some(0));
    assert!(
        stdout(&o).contains(&not_written(d.path(), why)),
        "{}",
        stdout(&o)
    );
    assert!(!shared.join("reference-transaction").exists());

    // a line the user added stays: remove prints it
    let text = format!("#!/bin/sh\n{}\n", hook_line(bin()));
    put(&shared.join("reference-transaction"), &text);
    let o = plaz(d.path(), &["--remove"]);
    assert_eq!(o.status.code(), Some(0));
    assert!(
        stdout(&o).contains(&format!(
            "hook: {} {why}; remove this line from it:\n{}\n",
            hook_file(d.path()).display(),
            hook_line(bin())
        )),
        "{}",
        stdout(&o)
    );
    assert_eq!(read(shared.join("reference-transaction")), text);
}

#[test]
fn both_earlier_hook_lines_are_replaced_where_they_stand() {
    let exe = "'/old/plaz'";
    for old in [
        format!("[ \"$1\" = committed ] && [ -x {exe} ] && {exe} hook </dev/null >/dev/null 2>&1 & {MARK}"),
        format!("{{ [ \"$1\" = committed ] && [ -x {exe} ] && {exe} hook; }} </dev/null >/dev/null 2>&1 & {MARK}"),
    ] {
        let d = committed();
        let file = hook_file(d.path());
        put(&file, format!("#!/bin/sh\necho a\n{old}\necho b\n"));
        plaz(d.path(), &["--scope", "local"]);
        assert_eq!(
            read(&file),
            format!("#!/bin/sh\necho a\n{}\necho b\n", hook_line(bin()))
        );
    }
}
