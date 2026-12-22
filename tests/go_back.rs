//! `penjing go-back`, as a command: an app in a throwaway home, with the copy an update kept. No network.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Home(PathBuf);

impl Home {
    fn new(tag: &str) -> Home {
        let d = std::env::temp_dir().join(format!("penjing-goback-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let h = Home(d);
        h.file(
            ".config/penjing/apps/tool.toml",
            "id = \"tool\"\nname = \"Tool\"\nprocess = [\"penjing-no-such\"]\n[source]\ngithub = \"o/tool\"\n[install]\nkind = \"tar\"\npath = \"~/.local/opt/tool\"\nfrom = \".\"\nexec = \"tool\"\nversion_file = \"~/.local/opt/tool.version\"\n",
        );
        h.file(".local/opt/tool/tool", "two");
        h.file(".local/opt/tool.version", "v2.0\n");
        h.file(".local/opt/tool.bak-v1.0-20261201-101010/tool", "one");
        h
    }
    fn file(&self, p: &str, text: &str) {
        let f = self.0.join(p);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, text).unwrap();
    }
    fn read(&self, p: &str) -> String {
        std::fs::read_to_string(self.0.join(p)).unwrap_or_default()
    }
    fn run(&self, caller: &str, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_penjing"))
            .args(args)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", &self.0)
            .env("PENJING_CALLER", caller)
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn text(o: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
}

fn versions(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> =
        std::fs::read_dir(dir).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
    v.sort();
    v
}

#[test]
fn an_app_goes_back_when_the_user_says_so() {
    let h = Home::new("user");
    let o = h.run("cli", &["go-back", "--json"]);
    assert!(text(&o).contains("\"back\":\"v1.0\""), "{}", text(&o));
    assert!(text(&h.run("cli", &["apps", "--json"])).contains("\"back\":\"v1.0\""), "the window reads it from here");
    // Nobody to ask and no -y: refused, and nothing moved.
    let o = h.run("cli", &["go-back", "tool"]);
    assert!(!o.status.success() && text(&o).contains("no terminal to ask on"), "{}", text(&o));
    assert_eq!(h.read(".local/opt/tool/tool"), "two");
    let o = h.run("cli", &["go-back", "penjing:tool", "-y"]);
    assert!(o.status.success() && text(&o).contains("Tool: back on v1.0."), "{}", text(&o));
    assert_eq!((h.read(".local/opt/tool/tool"), h.read(".local/opt/tool.version")), ("one".into(), "v1.0\n".into()));
    let there = versions(&h.0.join(".local/opt"));
    assert!(there.len() == 3 && there[1].starts_with("tool.bak-v2.0-"), "{there:?}");
    assert!(h.read(".local/state/penjing/history.jsonl").contains("from v2.0 back to v1.0"));
    let o = h.run("cli", &["go-back", "tool", "-y"]);
    assert!(!o.status.success() && text(&o).contains("no older copy"), "{}", text(&o));
}

#[test]
fn an_agent_may_look_and_not_do_it() {
    let h = Home::new("agent");
    assert!(h.run("agent", &["go-back"]).status.success());
    let o = h.run("agent", &["go-back", "tool", "-y"]);
    assert!(!o.status.success() && text(&o).contains("the user's to do"), "{}", text(&o));
    assert_eq!(h.read(".local/opt/tool/tool"), "two");
}

/// The notes go where the update check reads them, with XDG_STATE_HOME set too: else "Update all" would bring the
/// version back that the user just left (review 22.12.2026).
#[test]
fn the_notes_are_where_the_check_looks() {
    let h = Home::new("xdg");
    let state = h.0.join("elsewhere");
    let o = Command::new(env!("CARGO_BIN_EXE_penjing"))
        .args(["go-back", "tool", "-y"])
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", &h.0)
        .env("XDG_STATE_HOME", &state)
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", text(&o));
    assert_eq!(h.read("elsewhere/penjing/github-release/tool.left"), "v2.0\n");
    assert!(!h.0.join(".local/state").exists());
}
