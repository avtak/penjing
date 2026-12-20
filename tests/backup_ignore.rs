//! backup-check's ignore list (~/.config/penjing/backup-ignore): run against a throwaway home.

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

struct Tmp(PathBuf);

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write(p: &Path, text: &str) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

fn git(dir: &Path, args: &[&str]) {
    let ok = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@t")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@t")
        .stdout(Stdio::null())
        .status()
        .unwrap()
        .success();
    assert!(ok, "git {args:?}");
}

fn repo(p: &Path) {
    std::fs::create_dir_all(p).unwrap();
    git(p, &["init", "-q", "-b", "main"]);
    write(&p.join("a.txt"), "a");
    git(p, &["add", "."]);
    git(p, &["commit", "-qm", "a"]);
}

/// A home with ~/scratch (two repos, no remote, 2 MB of ignored data) and ~/dev/proj (main pushed to a bare repo;
/// branches br/x and keep-me one commit ahead each). Returns the temp root.
fn build(tag: &str) -> Tmp {
    let t = Tmp(std::env::temp_dir().join(format!("penjing-test-{tag}-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&t.0);
    let h = t.0.join("home");
    std::fs::create_dir_all(&h).unwrap();
    for n in ["one", "two"] {
        repo(&h.join("scratch").join(n));
    }
    let one = h.join("scratch/one");
    write(&one.join(".gitignore"), "data_local/\n");
    git(&one, &["add", "."]);
    git(&one, &["commit", "-qm", "ignore"]);
    std::fs::create_dir_all(one.join("data_local")).unwrap();
    std::fs::write(one.join("data_local/set.bin"), vec![b'x'; 2 * 1024 * 1024]).unwrap();
    let remote = t.0.join("remote.git");
    std::fs::create_dir_all(&remote).unwrap();
    git(&remote, &["init", "-q", "--bare"]);
    let proj = h.join("dev/proj");
    repo(&proj);
    git(&proj, &["remote", "add", "origin", remote.to_str().unwrap()]);
    git(&proj, &["push", "-q", "origin", "main"]);
    for b in ["br/x", "keep-me"] {
        git(&proj, &["checkout", "-q", "-b", b]);
        write(&proj.join("b.txt"), b);
        git(&proj, &["add", "."]);
        git(&proj, &["commit", "-qm", b]);
        git(&proj, &["checkout", "-q", "main"]);
    }
    t
}

fn status(home: &Path) -> Vec<(String, String, String)> {
    let o = Command::new("python3")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/backup-check/backup_check.py"))
        .arg("status")
        .env("HOME", home)
        .env_remove("XDG_CONFIG_HOME")
        .env("PENJING_BACKUP_BIG_MB", "1")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let v: Value =
        serde_json::from_slice(&o.stdout).unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&o.stderr)));
    v["checks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            (
                c["id"].as_str().unwrap().into(),
                c["state"].as_str().unwrap().into(),
                c["detail"].as_str().unwrap().into(),
            )
        })
        .collect()
}

fn get<'a>(c: &'a [(String, String, String)], id: &str) -> &'a (String, String, String) {
    c.iter().find(|x| x.0 == id).unwrap_or_else(|| panic!("{id}: {c:?}"))
}

#[test]
fn without_an_ignore_file_everything_is_counted() {
    let t = build("bi-none");
    let c = status(&t.0.join("home"));
    assert!(get(&c, "no-remote").2.contains("2 of 3") && get(&c, "no-remote").2.contains("~/scratch/one"), "{c:?}");
    assert!(get(&c, "unpushed").2.contains("~/dev/proj (2 commits)"), "{c:?}");
    assert!(get(&c, "ignored-data").2.contains("~/scratch/one/data_local"), "{c:?}");
    for id in ["no-remote", "unpushed", "ignored-data"] {
        assert!(get(&c, id).2.contains("add it to ~/.config/penjing/backup-ignore."), "{id}: {c:?}");
        assert!(!get(&c, id).2.contains("not counted"), "{id}: {c:?}");
    }
}

#[test]
fn ignored_folders_and_branches_are_left_out_and_said_so() {
    let t = build("bi-some");
    let h = t.0.join("home");
    write(&h.join(".config/penjing/backup-ignore"), "# throwaway\n\n~/scratch\n~/dev/proj:br/*\n");
    let c = status(&h);
    let nr = get(&c, "no-remote");
    assert!(!nr.2.contains("2 of"), "{c:?}");
    assert!(nr.2.contains("2 repositories in 1 ignored folder not counted"), "{c:?}");
    assert!(!nr.2.contains("scratch/one"), "{c:?}");
    let up = get(&c, "unpushed");
    assert_eq!(up.1, "warn", "{c:?}");
    assert!(up.2.contains("~/dev/proj (1 commit)"), "br/x is not counted, keep-me still is: {c:?}");
    assert!(up.2.contains("1 commit on ignored branches not counted"), "{c:?}");
    let ig = get(&c, "ignored-data");
    assert_eq!(ig.1, "ok", "{c:?}");
    assert!(ig.2.contains("1 ignored folder not checked"), "{c:?}");
}

#[test]
fn ignoring_the_last_branch_makes_unpushed_ok() {
    let t = build("bi-all");
    let h = t.0.join("home");
    write(&h.join("xdg/penjing/backup-ignore"), "~/dev/proj:br/*\n~/dev/proj:keep-me\n");
    let o = Command::new("python3")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/backup-check/backup_check.py"))
        .arg("status")
        .env("HOME", &h)
        .env("XDG_CONFIG_HOME", h.join("xdg"))
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    let up = v["checks"].as_array().unwrap().iter().find(|c| c["id"] == "unpushed").unwrap();
    assert_eq!(up["state"], "ok", "{up}");
    assert!(up["detail"].as_str().unwrap().contains("2 commits on ignored branches not counted"), "{up}");
}
