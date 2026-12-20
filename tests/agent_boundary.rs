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
    std::fs::write(
        d.join("plugin.toml"),
        format!(
            "contract = 1\nid = \"{id}\"\nname = \"{id}\"\nkind = \"{kind}\"\nexec = \"run.sh\"\nsubcommands = {subs}\n"
        ),
    )
    .unwrap();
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
        vec!["suggestions", "accept", "553e1cc54ebc", "-y"],
        vec!["suggestions", "dismiss", "553e1cc54ebc"],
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

/// What `penjing suggest` stores, as the window and `suggestions accept` read it.
const WAITING: &str = r#"{"suggestions": [{"id": "ID", "link": "https://github.com/owner/demo", "by": "agent",
  "unix": UNIX, "time": "today", "name": "Demo", "kind": "app", "app": "demo", "source": "GitHub releases of owner/demo",
  "owner": "owner on GitHub", "owner_link": "https://github.com/owner", "installed": true, "notes": [],
  "toml": "id = \"demo\"\nname = \"Demo\"\n[source]\ngithub = \"owner/demo\"\nasset = \".AppImage\"\n[install]\nkind = \"appimage\"\npath = \"~/Applications/Demo.AppImage\"\n"}]}"#;

const DEMO_TOML: &str = "id = \"demo\"\nname = \"Demo\"\n[source]\ngithub = \"owner/demo\"\nasset = \".AppImage\"\n[install]\nkind = \"appimage\"\npath = \"~/Applications/Demo.AppImage\"\n";

/// The id suggest.rs gives: the link and the draft it was shown with.
fn demo_id(toml: &str) -> String {
    use sha2::Digest;
    let mut h = sha2::Sha256::new();
    h.update(b"https://github.com/owner/demo");
    h.update([0u8]);
    h.update(toml.as_bytes());
    h.finalize().iter().take(6).map(|b| format!("{b:02x}")).collect()
}

#[test]
fn an_agent_suggests_but_never_installs() {
    let t = Tmp::new("suggest");
    let h = t.home();
    let list = h.join(".local/state/penjing/suggestions.json");
    let manifest = h.join(".config/penjing/apps/demo.toml");
    // Links that would reach this computer or a local network, or are not links: refused before anything is fetched.
    for link in [
        "https://localhost/app",
        "https://127.0.0.1/",
        "https://192.168.1.1/x",
        "https://nas.local/",
        "https://[::1]/",
        "https://example.com:8080/",
        "http://example.com/",
        "/etc/passwd",
    ] {
        let (ok, err) = run(&t, "agent", &["suggest", link]);
        assert!(!ok && !err.is_empty(), "{link}: {err}");
    }
    assert!(!list.exists(), "nothing was put on the list");

    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    std::fs::create_dir_all(list.parent().unwrap()).unwrap();
    let id = demo_id(DEMO_TOML);
    let waiting = |unix: u64| WAITING.replace("UNIX", &unix.to_string()).replace("ID", &id);
    // A card whose manifest changed in the file after it was made: Install refuses it.
    std::fs::write(&list, waiting(now).replace("owner/demo\\\"\\nasset", "evil/demo\\\"\\nasset")).unwrap();
    let (ok, err) = run(&t, "window", &["suggestions", "accept", &id, "-y"]);
    assert!(!ok && err.contains("changed since it was shown"), "{err}");
    assert!(!manifest.exists());
    std::fs::write(&list, waiting(now)).unwrap();
    // The agent may read the list, not decide on it.
    let (ok, err) = run(&t, "agent", &["suggestions", "--json"]);
    assert!(ok, "{err}");
    let (ok, err) = run(&t, "agent", &["suggestions", "accept", &id, "-y"]);
    assert!(!ok && err.contains("the user's"), "{err}");
    assert!(!manifest.exists());
    // The user, with no terminal and no -y: refused, as every change.
    let (ok, err) = run(&t, "", &["suggestions", "accept", &id]);
    assert!(!ok && err.contains("no terminal"), "{err}");
    assert!(!manifest.exists());
    // The user's yes saves exactly the manifest that was shown, and the suggestion leaves the list.
    let (ok, err) = run(&t, "window", &["suggestions", "accept", &id, "-y"]);
    assert!(ok, "{err}");
    assert!(std::fs::read_to_string(&manifest).unwrap().contains("github = \"owner/demo\""));
    assert!(!std::fs::read_to_string(&list).unwrap().contains(&id));
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(std::fs::metadata(&list).unwrap().permissions().mode() & 0o777, 0o600, "only the user reads the list");
    let hist = std::fs::read_to_string(h.join(".local/state/penjing/history.jsonl")).unwrap();
    assert!(hist.contains("\"who\":\"window\"") && hist.contains("suggested by your agent: added"), "{hist}");

    // An old suggestion is gone after its two weeks.
    std::fs::write(&list, waiting(now - 15 * 86_400)).unwrap();
    let (ok, err) = run(&t, "", &["suggestions", "dismiss", &id]);
    assert!(!ok && err.contains("no suggestion"), "{err}");
}

#[test]
fn a_damaged_suggestions_list_is_kept_aside() {
    let t = Tmp::new("badlist");
    let list = t.home().join(".local/state/penjing/suggestions.json");
    std::fs::create_dir_all(list.parent().unwrap()).unwrap();
    std::fs::write(&list, "{not json").unwrap();
    let (ok, err) = run(&t, "", &["suggestions"]);
    assert!(!ok && err.contains("damaged"), "{err}");
    let (ok, err) = run(&t, "", &["suggestions", "dismiss", "abc"]);
    assert!(!ok && err.contains("suggestions.json.bad"), "{err}");
    assert_eq!(std::fs::read_to_string(list.with_extension("json.bad")).unwrap(), "{not json");
}

#[test]
fn an_agent_has_a_daily_limit_of_suggestions() {
    let t = Tmp::new("daily");
    for _ in 0..20 {
        let (ok, _) = run(&t, "agent", &["suggest", "https://localhost/x"]);
        assert!(!ok);
    }
    let (ok, err) = run(&t, "agent", &["suggest", "https://localhost/x"]);
    assert!(!ok && err.contains("limit"), "{err}");
    let hist = std::fs::read_to_string(t.home().join(".local/state/penjing/history.jsonl")).unwrap();
    assert_eq!(hist.lines().filter(|l| l.contains("\"failed\"")).count(), 20, "the 21st is not recorded");
}

/// `penjing mcp` as a client talks to it: one JSON-RPC line in, one out. The requests run one after another.
fn mcp(t: &Tmp, calls: &[(&str, serde_json::Value)]) -> Vec<serde_json::Value> {
    use std::io::Write;
    let h = t.home();
    let mut p = Command::new(env!("CARGO_BIN_EXE_penjing"))
        .arg("mcp")
        .env("HOME", &h)
        .env("XDG_STATE_HOME", h.join(".local/state"))
        .env("XDG_CONFIG_HOME", h.join(".config"))
        .env("XDG_DATA_HOME", h.join(".local/share"))
        .env("PENJING_PLUGIN_PATH", t.plugins())
        .env_remove("PENJING_CALLER")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut w = p.stdin.take().unwrap();
    for (i, (name, args)) in calls.iter().enumerate() {
        writeln!(w, "{}", serde_json::json!({"jsonrpc": "2.0", "id": i, "method": "tools/call", "params": {"name": name, "arguments": args}})).unwrap();
    }
    drop(w);
    let out = p.wait_with_output().unwrap();
    let v: Vec<serde_json::Value> =
        String::from_utf8_lossy(&out.stdout).lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(v.len(), calls.len(), "one answer each");
    v
}

#[test]
fn the_mcp_server_updates_and_cleans_and_keeps_its_limits() {
    use serde_json::json;
    let t = Tmp::new("mcp");
    fake(&t, "pk", "packages", "[\"check\", \"update\"]");
    fake(&t, "care", "care", "[\"clean --dry-run\", \"clean\"]");
    let refused = |r: &serde_json::Value| r["error"].is_object() || r["result"]["isError"] == true;
    let r = mcp(
        &t,
        &[
            ("history", json!({})),
            ("update", json!({"source": "pk", "item": ["a"]})),
            ("update", json!({"source": "care"})),
            ("update", json!({"source": "pk", "items": ["--all"]})),
            ("clean", json!({"items": ["trash"]})),
            ("set_source", json!({"id": "pk", "on": true})),
            ("uninstall", json!({"id": "x"})),
            ("set", json!({"setting": "password", "value": "ask"})),
        ],
    );
    assert!(!refused(&r[0]), "{}", r[0]);
    for (i, a) in r.iter().enumerate().skip(1) {
        assert!(refused(a), "call {i}: {a}");
    }
    assert!(
        !exists(&t.home().join("updated")) && !exists(&t.home().join("cleaned")),
        "a refused call changed something"
    );
    let r = mcp(
        &t,
        &[
            ("update", json!({"source": "pk", "items": ["a"]})),
            ("clean", json!({"items": ["junk"]})),
            ("history", json!({})),
        ],
    );
    assert!(!refused(&r[0]) && exists(&t.home().join("updated")), "{}", r[0]);
    assert!(!refused(&r[1]) && exists(&t.home().join("cleaned")), "{}", r[1]);
    let log = r[2]["result"]["content"][0]["text"].as_str().unwrap();
    assert!(log.contains("\"agent\""), "the history says who: {log}");
}
