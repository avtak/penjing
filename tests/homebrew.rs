//! The Homebrew source with a stand-in `brew` that answers as Homebrew 7.0.25 did in a container (31.12.2026).

use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Home(PathBuf);

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `old`: the version hello has. An upgrade puts the new one there, unless `broken` is there.
const BREW: &str = r#"#!/bin/sh
d="$HOME/brew"; echo "$*" >> "$d/calls"
case "$*" in
  "update --quiet") [ ! -e "$d/offline" ] || { echo "fatal: unable to access github.com" >&2; exit 1; } ;;
  "outdated --json=v2")
    [ "$(cat "$d/hello")" = 2.12.3 ] || h='{"name":"hello","installed_versions":["2.12.1"],"current_version":"2.12.3","pinned":false,"pinned_version":null},'
    echo "{\"formulae\":[$h{\"name\":\"jq\",\"installed_versions\":[\"1.7\"],\"current_version\":\"1.8.2\",\"pinned\":true,\"pinned_version\":\"1.7\"}],\"casks\":[]}" ;;
  "list --versions --formula") echo "hello $(cat "$d/hello")"; echo "jq 1.7"; echo "oniguruma 6.9.9 6.9.10" ;;
  "upgrade --formula -- hello") echo "==> Pouring hello"; [ -e "$d/broken" ] || echo 2.12.3 > "$d/hello" ;;
  "cleanup --dry-run") [ -e "$d/clean" ] || printf 'Would remove: x (58 files, 347.7KB)\n==> This operation would free approximately 1.5MB of disk space.\n' ;;
  cleanup) [ "$HOMEBREW_NO_AUTOREMOVE" = 1 ] && : > "$d/clean" ;;
  "autoremove --dry-run") printf '==> Would autoremove 2 unneeded formulae:\nbzip2\npcre2\n' ;;
  "leaves --installed-on-request") printf 'hello\njq\nsomeone/tap/tool\n' ;;
  *) echo "Error: unknown: $*" >&2; exit 1 ;;
esac
"#;

impl Home {
    fn new(name: &str) -> Home {
        let h = Home(std::env::temp_dir().join(format!("penjing-brew-{name}-{}", std::process::id())));
        let _ = std::fs::remove_dir_all(&h.0);
        // Where Homebrew without an administrator lives; it is not on PATH.
        let brew = h.0.join(".linuxbrew/bin/brew");
        std::fs::create_dir_all(brew.parent().unwrap()).unwrap();
        std::fs::create_dir_all(h.0.join("brew")).unwrap();
        std::fs::write(&brew, BREW).unwrap();
        std::fs::set_permissions(&brew, std::fs::Permissions::from_mode(0o755)).unwrap();
        h.write("hello", "2.12.1");
        h
    }

    fn write(&self, name: &str, text: &str) {
        std::fs::write(self.0.join("brew").join(name), text).unwrap();
    }

    fn calls(&self) -> String {
        std::fs::read_to_string(self.0.join("brew/calls")).unwrap_or_default()
    }

    fn brew(&self, args: &[&str]) -> Value {
        self.quiet("0", args)
    }

    fn quiet(&self, quiet: &str, args: &[&str]) -> Value {
        let o = Command::new("python3")
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/brew/brew.py"))
            .args(args)
            .env("HOME", &self.0)
            .env("PATH", "/usr/bin:/bin")
            .env("PENJING_NO_PROMPT", quiet)
            .output()
            .unwrap();
        serde_json::from_slice(&o.stdout).unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&o.stderr)))
    }
}

/// A Homebrew of this computer's own would be asked in the stand-in's place.
fn own_brew() -> bool {
    ["/home/linuxbrew/.linuxbrew/bin/brew", "/usr/bin/brew", "/bin/brew"].iter().any(|p| Path::new(p).exists())
}

#[test]
fn updates_wait_and_a_pinned_one_says_why() {
    if own_brew() {
        return;
    }
    let h = Home::new("check");
    assert_eq!(h.brew(&["detect"]), json!({"present": true}));
    let v = h.brew(&["check"]);
    assert_eq!(v["updates"], json!([{"id": "hello", "name": "hello", "installed": "2.12.1", "available": "2.12.3"}]));
    assert_eq!((&v["held"][0]["id"], &v["errors"]), (&json!("jq"), &json!([])));
    assert!(v["held"][0]["next"].as_str().unwrap().contains("brew unpin jq"));
    assert_eq!(h.brew(&["list"])["items"][2]["version"], "6.9.10", "the newest of two kept versions");
    // The reminder's quiet check fetches nothing; without a network the known list still answers, and it is said.
    std::fs::remove_file(h.0.join("brew/calls")).unwrap();
    h.quiet("1", &["check"]);
    assert!(!h.calls().contains("update"), "{}", h.calls());
    h.write("offline", "");
    let v = h.brew(&["check"]);
    assert_eq!(v["updates"].as_array().unwrap().len(), 1);
    assert!(v["errors"][0]["error"].as_str().unwrap().contains("could not be fetched"), "{v}");
}

/// On a machine with several users Homebrew is one user's: the others can run it, but its locks refuse them.
#[test]
fn another_users_homebrew_is_not_a_source_here() {
    if own_brew() {
        return;
    }
    let h = Home::new("theirs");
    let locks = h.0.join(".linuxbrew/var/homebrew/locks");
    std::fs::create_dir_all(&locks).unwrap();
    assert_eq!(h.brew(&["detect"]), json!({"present": true}));
    std::fs::set_permissions(&locks, std::fs::Permissions::from_mode(0o555)).unwrap();
    // An administrator writes everywhere.
    if std::fs::write(locks.join("try"), "").is_err() {
        assert_eq!(h.brew(&["detect"]), json!({"present": false}));
    }
}

#[test]
fn an_update_is_looked_for_afterwards() {
    if own_brew() {
        return;
    }
    let h = Home::new("update");
    h.write("broken", "");
    let v = h.brew(&["update", "hello", "jq", "-x"]);
    assert_eq!((&v["updated"], v["failed"].as_array().unwrap().len()), (&json!([]), 3), "{v}");
    std::fs::remove_file(h.0.join("brew/broken")).unwrap();
    assert_eq!(h.brew(&["update"])["updated"], json!(["hello"]));
    assert!(!h.calls().contains("upgrade --formula -- jq") && !h.calls().contains("-x"), "{}", h.calls());
}

#[test]
fn cleaning_old_versions_leaves_the_packages_nothing_needs() {
    if own_brew() {
        return;
    }
    let h = Home::new("clean");
    let v = h.brew(&["clean", "--dry-run"]);
    assert_eq!((&v["items"][0]["id"], &v["items"][0]["bytes"]), (&json!("brew-old"), &json!(1_572_864)));
    assert_eq!((&v["items"][1]["id"], &v["items"][1]["default"]), (&json!("brew-unused"), &json!(false)));
    let v = h.brew(&["clean", "brew-old"]);
    assert_eq!(v, json!({"cleaned": ["brew-old"], "failed": []}));
    assert!(!h.calls().lines().any(|l| l == "autoremove"), "{}", h.calls());
}

#[test]
fn a_setup_snapshot_keeps_homebrews_own_and_no_ones_tap() {
    if own_brew() {
        return;
    }
    let h = Home::new("snapshot");
    assert_eq!(h.brew(&["snapshot"]), json!({"items": ["hello", "jq"]}));
    let v = h.brew(&["restore", "--dry-run", "jq", "tree", "someone/tap/tool", "--force"]);
    assert_eq!((&v["install"], &v["have"]), (&json!(["tree"]), &json!(["jq"])));
    assert_eq!(v["skipped"].as_array().unwrap().len(), 2, "{v}");
}
