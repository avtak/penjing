//! Tools that update themselves: Codex, Deno, Flutter, rustup and Ollama, as stand-ins on a throwaway home with a
//! stand-in curl. Each is listed only when its maker has a newer release, and only what is listed is run.

use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;

struct Lab(PathBuf);

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The makers' answers, by address: GitHub's redirect to a tag, Deno's and Flutter's files.
const CURL: &str = r#"for a in "$@"; do url="$a"; done
case "$url" in
  https://github.com/openai/codex/releases/latest) printf %s https://github.com/openai/codex/releases/tag/rust-v0.180.0 ;;
  https://github.com/ollama/ollama/releases/latest) printf %s https://github.com/ollama/ollama/releases/tag/v0.40.26 ;;
  https://dl.deno.land/release-latest.txt) echo v2.9.10 ;;
  https://storage.googleapis.com/flutter_infra_release/*) cat "$HOME/flutter.json" ;;
  *) exit 7 ;;
esac"#;

impl Lab {
    fn new(tag: &str) -> Lab {
        let d = Lab(std::env::temp_dir().join(format!("penjing-selfup-{tag}-{}", std::process::id())));
        let _ = std::fs::remove_dir_all(&d.0);
        std::fs::create_dir_all(d.0.join("bin")).unwrap();
        // Only the stand-ins and these basics: no tool of this computer is ever run.
        for t in [
            "bash", "sh", "env", "python3", "cat", "grep", "sed", "awk", "head", "tail", "sort", "dirname", "readlink",
            "timeout", "touch",
        ] {
            let path = std::env::var("PATH").unwrap();
            if let Some(p) = path.split(':').map(|p| Path::new(p).join(t)).find(|p| p.is_file()) {
                std::os::unix::fs::symlink(p, d.0.join("bin").join(t)).unwrap();
            }
        }
        d.stub("bin/curl", CURL);
        d
    }

    fn write(&self, path: &str, text: &str) {
        let f = self.0.join(path);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, text).unwrap();
    }

    fn stub(&self, path: &str, body: &str) {
        use std::os::unix::fs::PermissionsExt;
        self.write(path, &format!("#!/bin/sh\n{body}\n"));
        std::fs::set_permissions(self.0.join(path), std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn ask(&self, args: &[&str]) -> Value {
        let o = Command::new("bash")
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/self-update/self-update.sh"))
            .args(args)
            .env("HOME", &self.0)
            .env("PATH", self.0.join("bin"))
            .output()
            .unwrap();
        serde_json::from_slice(&o.stdout).unwrap_or_else(|e| {
            panic!("{e}: {}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
        })
    }

    /// (installed, available) of the only update there is; None for none.
    fn waits(&self) -> Option<(String, String)> {
        let v = self.ask(&["check"]);
        assert_eq!(v["errors"], json!([]), "{v}");
        let u = v["updates"].as_array().unwrap();
        assert!(u.len() < 2, "{v}");
        u.first().map(|u| (u["installed"].as_str().unwrap().to_string(), u["available"].as_str().unwrap().to_string()))
    }

    fn ran(&self) -> bool {
        std::fs::remove_file(self.0.join("ran")).is_ok()
    }
}

fn pair(a: &str, b: &str) -> Option<(String, String)> {
    Some((a.into(), b.into()))
}

#[test]
fn codex_only_from_its_own_installer_and_only_with_an_update_command() {
    let d = Lab::new("codex");
    let codex = |help: &str| {
        format!(
            "case \"$*\" in --version) echo \"codex-cli $(cat ~/v)\" ;; --help) echo '{help}' ;; update) echo 0.180.0 > ~/v; touch ~/ran ;; *) touch ~/asked ;; esac"
        )
    };
    let own = ".codex/packages/standalone/releases/0.179.0/bin/codex";
    d.write("v", "0.179.0\n");
    d.stub(own, &codex("  update  Update Codex to the latest version"));
    std::fs::create_dir_all(d.0.join(".local/bin")).unwrap();
    // In ~/.local/bin, which is not on PATH here: a desktop session may lack it.
    std::os::unix::fs::symlink(d.0.join(own), d.0.join(".local/bin/codex")).unwrap();
    assert_eq!(d.waits(), pair("0.179.0", "0.180.0"));
    assert_eq!(d.ask(&["update"])["updated"], json!(["codex"]));
    assert!(d.ran() && d.waits().is_none());
    // An older one without the command would take "update" for a question to the model.
    d.write("v", "0.90.0\n");
    d.stub(own, &codex("  exec  Run Codex non-interactively"));
    assert_eq!(d.waits(), None);
    d.ask(&["update", "codex"]);
    assert!(!d.ran() && !d.0.join("asked").exists());
    // npm's copy is npm's.
    std::fs::remove_file(d.0.join(".local/bin/codex")).unwrap();
    d.stub("npm/lib/node_modules/@openai/codex/bin/codex.js", &codex("  update  Update"));
    std::os::unix::fs::symlink(d.0.join("npm/lib/node_modules/@openai/codex/bin/codex.js"), d.0.join("bin/codex"))
        .unwrap();
    assert_eq!((d.waits(), d.ask(&["list"])["items"].clone()), (None, json!([])));
}

#[test]
fn deno_only_on_its_stable_channel() {
    let d = Lab::new("deno");
    d.stub(".deno/bin/deno", "case \"$*\" in --version) cat ~/v ;; upgrade) echo 'deno 2.9.10 (stable, release, x86_64-unknown-linux-gnu)' > ~/v; touch ~/ran ;; esac");
    d.write("v", "deno 2.8.1 (stable, release, x86_64-unknown-linux-gnu)\nv8 14.9\n");
    assert_eq!(d.waits(), pair("2.8.1", "2.9.10"));
    assert_eq!(d.ask(&["update", "deno"])["updated"], json!(["deno"]));
    assert!(d.ran() && d.waits().is_none());
    for other in ["deno 2.5.9 (lts, release, x86_64-unknown-linux-gnu)", "deno 2.8.1+3a1f (canary, release, x)"] {
        d.write("v", other);
        assert_eq!(d.waits(), None, "{other}");
        d.ask(&["update"]);
        assert!(!d.ran(), "{other}");
    }
}

#[test]
fn flutter_follows_its_channel_and_keeps_someones_commits() {
    let d = Lab::new("flutter");
    let release = |v: &str, c: &str, h: &str| json!({"version": v, "channel": c, "hash": h});
    let all = json!({"current_release": {"stable": "s2", "beta": "b1", "dev": "x"}, "releases": [
        release("3.51.0-0.2.pre", "beta", "b1"), release("3.50.4", "stable", "s2"), release("3.47.7", "stable", "s1"),
        release("3.50.0-0.1.pre", "beta", "b0")]});
    d.write("flutter.json", &all.to_string());
    let note = |v: &str, c: &str| {
        d.write(
            "sdk/bin/cache/flutter.version.json",
            &json!({"frameworkVersion": v, "channel": c, "frameworkRevision": "s1"}).to_string(),
        );
    };
    d.stub("bin/git", "cat ~/head");
    d.write("head", "s1\n");
    d.stub(
        "sdk/bin/flutter",
        "[ \"$*\" = upgrade ] && touch ~/ran && sed -i s/3.47.7/3.50.4/ ~/sdk/bin/cache/flutter.version.json",
    );
    std::fs::create_dir_all(d.0.join(".local/bin")).unwrap();
    std::os::unix::fs::symlink(d.0.join("sdk/bin/flutter"), d.0.join(".local/bin/flutter")).unwrap();
    note("3.50.0-0.1.pre", "beta");
    assert_eq!(d.waits(), pair("3.50.0-0.1.pre", "3.51.0-0.2.pre"));
    note("3.47.7", "stable");
    assert_eq!(d.waits(), pair("3.47.7", "3.50.4"));
    assert_eq!(d.ask(&["update"])["updated"], json!(["flutter"]));
    assert!(d.ran() && d.waits().is_none());
    // `flutter upgrade` resets to the release. A commit made since Flutter wrote its note, and a version that is no
    // release: both have work of the user's.
    note("3.47.7", "stable");
    d.write("head", "mine\n");
    assert_eq!(d.waits(), None, "a commit of the user's");
    d.ask(&["update"]);
    assert!(!d.ran());
    d.write("head", "s1\n");
    for (v, c) in [("3.47.8-0.0.pre-2", "stable"), ("3.47.7", "main"), ("3.47.7", "[user-branch]")] {
        note(v, c);
        assert_eq!(d.waits(), None, "{v} on {c}");
        d.ask(&["update"]);
        assert!(!d.ran(), "{v} on {c}");
    }
}

#[test]
fn rustup_says_itself_what_waits() {
    let d = Lab::new("rustup");
    // `check` ends with 100 when nothing waits.
    d.stub(".cargo/bin/rustup", "case \"$*\" in --version) echo 'rustup 1.29.0 (28d1352db 2026-03-05)' ;; check) cat ~/said; exit $(cat ~/code) ;; update) echo 'stable-x86_64-unknown-linux-gnu - up to date: 1.97.1 (a 2026-12-10)' > ~/said; echo 100 > ~/code; touch ~/ran ;; esac");
    let says = |text: &str, code: &str| {
        d.write("said", text);
        d.write("code", code);
    };
    says(
        "stable-x86_64-unknown-linux-gnu - \u{1b}[1mupdate available\u{1b}[0m: 1.96.0 (b 2026-11-01) -> 1.97.1 (a 2026-12-10)\nrustup - up to date : 1.29.0\n",
        "0",
    );
    assert_eq!(d.waits(), pair("1.96.0", "1.97.1"));
    let v = d.ask(&["update"]);
    assert_eq!(v["updated"], json!(["rustup"]));
    assert_eq!(v["notes"][0], "Rust (rustup): 1.96.0 -> 1.97.1. Restart it if it is open.");
    assert!(d.ran() && d.waits().is_none());
    // The words of rustup before 1.29, and a nightly, whose number stays for weeks.
    says(
        "stable-x86_64-unknown-linux-gnu - Up to date : 1.97.1 (a 2026-12-10)\nnightly-x86_64-unknown-linux-gnu - Update available : 1.99.0-nightly (c 2026-12-01) -> 1.99.0-nightly (d 2026-12-26)\n",
        "0",
    );
    assert_eq!(d.waits(), pair("1.99.0-nightly 2026-12-01", "1.99.0-nightly 2026-12-26"));
    // Only toolchains that stay as they are: nothing to say. No answer: an error, not "up to date".
    says("", "100");
    assert_eq!(d.waits(), None);
    says("", "1");
    assert_eq!(d.ask(&["check"])["errors"][0]["id"], "rustup");
    assert_eq!(d.ask(&["list"])["items"][0]["version"], "1.29.0", "the list asks nobody");
}

#[test]
fn ollama_is_told_and_never_run() {
    let d = Lab::new("ollama");
    d.stub("bin/ollama", "case \"$*\" in --version) echo 'Warning: could not connect to a running Ollama instance' >&2; echo 'Warning: client version is 0.40.1' ;; *) touch ~/ran ;; esac");
    let v = d.ask(&["check"]);
    assert_eq!((&v["updates"], &v["errors"]), (&json!([]), &json!([])));
    let h = &v["held"][0];
    assert_eq!((h["installed"].as_str(), h["available"].as_str()), (Some("0.40.1"), Some("0.40.26")), "{v}");
    assert!(h["next"].as_str().unwrap().contains("ollama.com/install.sh"), "{v}");
    assert_eq!(d.ask(&["update"]), json!({"updated": [], "failed": [], "notes": []}));
    assert!(d.ask(&["update", "ollama"])["failed"][0]["error"].as_str().unwrap().contains("in a terminal"));
    assert!(!d.ran());
}
