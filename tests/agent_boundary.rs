//! The engine asks before it changes something and, with nobody to ask, refuses instead of going ahead; it refuses
//! what is the user's to an agent (`PENJING_CALLER=agent`, which `penjing mcp` sets). Fake plugins and a throwaway
//! home: nothing outside the temporary folder changes.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

struct Tmp(PathBuf);

impl Tmp {
    fn new(tag: &str) -> Tmp {
        let p = std::env::temp_dir().join(format!("penjing-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(p.join("home")).unwrap();
        Tmp(p)
    }
    fn home(&self) -> PathBuf {
        self.0.join("home")
    }
    fn plugins(&self) -> PathBuf {
        self.0.join("plugins")
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const SCRIPT: &str = r#"#!/bin/sh
case "$1" in
  clean)
    if [ "$2" = "--dry-run" ]; then
      echo '{"items":[{"id":"junk","detail":"a thing","bytes":10,"permanent":false}]}'
    else
      touch "$HOME/cleaned"; echo '{"cleaned":["junk"],"failed":[]}'
    fi ;;
  check) echo '{"updates":[{"id":"a","installed":"1","available":"2"}]}' ;;
  update) touch "$HOME/updated"; echo '{"updated":["a"],"failed":[]}' ;;
  status) echo '{"items":[{"id":"app:Thing","name":"Thing","bytes":5}],"settings":[]}' ;;
  stop) touch "$HOME/stopped"; echo '{"notes":[]}' ;;
esac
"#;

fn fake(t: &Tmp, id: &str, kind: &str, subs: &str) {
    use std::os::unix::fs::PermissionsExt;
    let d = t.plugins().join(id);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("plugin.toml"), format!("contract = 1\nid = \"{id}\"\nname = \"{id}\"\nkind = \"{kind}\"\nexec = \"run.sh\"\nsubcommands = {subs}\n")).unwrap();
    std::fs::write(d.join("run.sh"), SCRIPT).unwrap();
    std::fs::set_permissions(d.join("run.sh"), std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// (exit ok, stderr) of the real penjing, stdin closed (no terminal), as `who` ("" leaves it unset).
fn run(t: &Tmp, who: &str, args: &[&str]) -> (bool, String) {
    let h = t.home();
    let mut c = Command::new(env!("CARGO_BIN_EXE_penjing"));
    c.args(args)
        .env("HOME", &h)
        .env("XDG_STATE_HOME", h.join(".local/state"))
        .env("XDG_CONFIG_HOME", h.join(".config"))
        .env("XDG_DATA_HOME", h.join(".local/share"))
        .env("PENJING_PLUGIN_PATH", t.plugins())
        .env_remove("PENJING_CALLER")
        .stdin(Stdio::null())
        .stdout(Stdio::null());
    if !who.is_empty() {
        c.env("PENJING_CALLER", who);
    }
    let o = c.output().unwrap();
    (o.status.success(), String::from_utf8_lossy(&o.stderr).into_owned())
}

fn exists(p: &Path) -> bool {
    p.exists()
}

#[test]
fn a_change_with_no_terminal_and_no_yes_is_refused() {
    let t = Tmp::new("noterm");
    fake(&t, "fakeclean", "care", r#"["clean --dry-run", "clean", "status", "stop"]"#);
    fake(&t, "fakeupd", "packages", r#"["check", "update"]"#);
    let h = t.home();

    let (ok, err) = run(&t, "", &["clean", "-p", "fakeclean"]);
    assert!(!ok && err.contains("no terminal") && err.contains("-y"), "{err}");
    assert!(!exists(&h.join("cleaned")));
    let (ok, err) = run(&t, "", &["clean", "-p", "fakeclean", "-y"]);
    assert!(ok, "{err}");
    assert!(exists(&h.join("cleaned")));

    let (ok, err) = run(&t, "", &["update", "-p", "fakeupd"]);
    assert!(!ok && err.contains("no terminal"), "{err}");
    assert!(!exists(&h.join("updated")));
    let (ok, err) = run(&t, "", &["update", "-p", "fakeupd", "-y"]);
    assert!(ok, "{err}");
    assert!(exists(&h.join("updated")));

    let (ok, err) = run(&t, "", &["stop", "app:Thing"]);
    assert!(!ok && err.contains("no terminal"), "{err}");
    assert!(!exists(&h.join("stopped")));
    let (ok, err) = run(&t, "", &["stop", "app:Thing", "-y"]);
    assert!(ok, "{err}");
    assert!(exists(&h.join("stopped")));

    // Files: refused before anything moves.
    let f = h.join("keep.txt");
    std::fs::write(&f, "mine").unwrap();
    let (ok, err) = run(&t, "", &["trash", f.to_str().unwrap()]);
    assert!(!ok && err.contains("no terminal"), "{err}");
    assert!(f.is_file());
    let (ok, err) = run(&t, "", &["appdata", "clear", ".cache/x"]);
    assert!(!ok && err.contains("no terminal"), "{err}");
}

#[test]
fn commands_the_mcp_server_never_offers_are_refused_to_an_agent() {
    let t = Tmp::new("agent");
    let h = t.home();
    let f = h.join("keep.txt");
    std::fs::write(&f, "mine").unwrap();
    let file = f.to_str().unwrap();
    for args in [
        vec!["trash", file, "-y"],
        vec!["appdata", "clear", ".cache/x", "-y"],
        vec!["repo", "add", "anything", "-y"],
        vec!["repo", "remove", "anything"],
        vec!["setup", "restore", file, "-y"],
        vec!["setup", "restore", file],
        vec!["setup-source", "snap", "-y"],
        vec!["save-app"],
        vec!["add", "https://example.invalid/x", "--write"],
        vec!["add", "https://example.invalid/x", "-y"],
        vec!["uninstall", "system:cowsay", "-y"],
        vec!["uninstall", "system:cowsay"],
        vec!["enable", "flatpak"],
        vec!["set", "password", "x"],
    ] {
        let (ok, err) = run(&t, "agent", &args);
        assert!(!ok && err.contains("the user's"), "{args:?}: {err}");
    }
    assert!(f.is_file());
    // A dry run of a restore only reads: not refused for being an agent's.
    let (_, err) = run(&t, "agent", &["setup", "restore", file, "--dry-run"]);
    assert!(!err.contains("the user's"), "{err}");
    // Nor the plan of an uninstall (MCP's uninstall_preview).
    let (_, err) = run(&t, "agent", &["uninstall", "system:cowsay", "--dry-run"]);
    assert!(!err.contains("the user's"), "{err}");
}
