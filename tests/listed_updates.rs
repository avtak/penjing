//! What "Update all" does is what the list showed (08.12.2026): PackageKit's "Bug fix" updates are listed like any
//! other, and Claude Code is listed when its release file names a newer version, and updated only then. Stand-in
//! tools on a throwaway home; nothing is installed and the network is not used.

use std::path::{Path, PathBuf};
use std::process::Command;

fn lab(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("penjing-listed-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("bin")).unwrap();
    // Only the stand-ins and these basics are on PATH: a real claude, agy or bun is never run.
    for t in [
        "bash", "sh", "env", "python3", "cat", "grep", "sed", "awk", "head", "tail", "sort", "dirname", "readlink",
        "timeout", "mktemp", "rm", "cut",
    ] {
        if let Some(p) = std::env::var("PATH").unwrap().split(':').map(|d| Path::new(d).join(t)).find(|p| p.is_file()) {
            std::os::unix::fs::symlink(p, d.join("bin").join(t)).unwrap();
        }
    }
    d
}

fn stub(lab: &Path, name: &str, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    let f = lab.join("bin").join(name);
    std::fs::write(&f, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn plugin(lab: &Path, file: &str, args: &[&str]) -> serde_json::Value {
    let o = Command::new("bash")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins").join(file))
        .args(args)
        .env("HOME", lab)
        .env("PATH", lab.join("bin"))
        .env("PENJING_NO_PROMPT", "1")
        .env_remove("CLAUDE_CONFIG_DIR")
        .output()
        .unwrap();
    serde_json::from_slice(&o.stdout)
        .unwrap_or_else(|e| panic!("{e}: {}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}

#[test]
fn bug_fix_updates_are_listed() {
    let d = lab("pk");
    // zypper's path: the same parser as dnf's, without dnf5daemon (a real one must not be asked).
    stub(&d, "zypper", "exit 0");
    stub(&d, "rpm", "echo 1.0-4.fc45");
    stub(
        &d,
        "pkcon",
        "printf 'Transaction:\\tGetting updates\\nResults:\\nBug fix     \\tgettext-1.0-5.fc45.x86_64 (updates)\\tGNU tools\\n'\n\
         printf 'Bug fix passt-0^20261204.ga39d958-1.fc45.x86_64 (updates)\\nSecurity    \\tgtk4-devel-4.22-1.fc45.x86_64 (updates)\\n'",
    );
    let v = plugin(&d, "system/system.sh", &["check"]);
    let got: Vec<(&str, &str)> = v["updates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|u| (u["id"].as_str().unwrap(), u["available"].as_str().unwrap()))
        .collect();
    assert_eq!(
        got,
        [("gettext", "1.0-5.fc45"), ("passt", "0^20261204.ga39d958-1.fc45"), ("gtk4-devel", "4.22-1.fc45")]
    );
    let _ = std::fs::remove_dir_all(&d);
}

/// A fresh system has Flatpak remotes and nothing installed: they are not asked, which can take minutes (KDE VM,
/// 22.12.2026). With an app installed they are.
#[test]
fn flatpak_remotes_are_asked_only_with_something_installed() {
    let d = lab("flatpak");
    let remote = format!("echo asked >> {}/asked; printf 'org.x.App\\tApp\\tstable\\t2.0\\n'", d.display());
    stub(&d, "flatpak", &format!("case \"$1\" in remote-ls) {remote} ;; esac"));
    let v = plugin(&d, "flatpak/flatpak.sh", &["check"]);
    assert_eq!(v, serde_json::json!({"updates": [], "errors": []}));
    assert!(!d.join("asked").exists());
    // A list that fails is an error, never "nothing installed, up to date".
    stub(&d, "flatpak", "echo 'error: no system bus' >&2; exit 1");
    let o = Command::new("bash")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/flatpak/flatpak.sh"))
        .arg("check")
        .env("PATH", d.join("bin"))
        .output()
        .unwrap();
    assert!(!o.status.success() && o.stdout.is_empty(), "{}", String::from_utf8_lossy(&o.stdout));
    let list = "printf 'org.x.App\\tstable\\t1.0\\n'";
    stub(&d, "flatpak", &format!("case \"$1\" in list) {list} ;; remote-ls) {remote} ;; esac"));
    let v = plugin(&d, "flatpak/flatpak.sh", &["check"]);
    assert_eq!(
        (v["updates"][0]["id"].as_str(), v["updates"][0]["installed"].as_str(), v["updates"][0]["available"].as_str()),
        (Some("org.x.App//stable"), Some("1.0"), Some("2.0")),
        "{v}"
    );
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn claude_code_is_listed_and_only_what_is_listed_updates() {
    let d = lab("claude");
    let h = d.display();
    std::fs::write(d.join("version"), "2.1.337\n").unwrap();
    stub(
        &d,
        "claude",
        &format!("case \"$1\" in --version) cat {h}/version ;; update) echo 2.1.339 > {h}/version ;; esac"),
    );
    // agy is at its newest: it must not be needed for Claude Code to update, nor be updated along with it.
    stub(&d, "agy", &format!("case \"$1\" in --version) echo 1.5.26 ;; update) echo ran > {h}/agy-ran ;; esac"));
    stub(
        &d,
        "curl",
        "case \"$*\" in\n *claude-code-releases/latest) echo 2.1.339 ;;\n *claude-code-releases/stable) echo 2.1.332 ;;\n *antigravity*) echo '[{\"version\":\"1.5.26\"}]' ;;\n *) exit 7 ;;\nesac",
    );
    let check = || plugin(&d, "self-update/self-update.sh", &["check"]);
    let v = check();
    assert_eq!(
        v["updates"],
        serde_json::json!([{"id": "claude", "name": "Claude Code", "installed": "2.1.337", "available": "2.1.339"}])
    );
    assert_eq!(v["errors"], serde_json::json!([]));
    // On the stable channel the newer "latest" is not offered.
    std::fs::create_dir_all(d.join(".claude")).unwrap();
    std::fs::write(d.join(".claude/settings.json"), r#"{"autoUpdatesChannel":"stable"}"#).unwrap();
    assert_eq!(check()["updates"], serde_json::json!([]));
    std::fs::remove_file(d.join(".claude/settings.json")).unwrap();

    assert_eq!(plugin(&d, "self-update/self-update.sh", &["update"])["updated"], serde_json::json!(["claude"]));
    assert!(!d.join("agy-ran").exists(), "agy was not listed, so it is not updated");
    assert_eq!(check()["updates"], serde_json::json!([]));
    // Asked for by name, one that is at its newest is not run either.
    let v = plugin(&d, "self-update/self-update.sh", &["update", "agy"]);
    assert_eq!(v["failed"][0]["error"], "no update is waiting for it", "{v}");
    assert!(!d.join("agy-ran").exists());
    // No answer: said, not taken for up to date.
    stub(&d, "curl", "exit 7");
    assert_eq!(check()["errors"].as_array().unwrap().len(), 2);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn hermes_is_asked_by_its_own_check_and_another_hermes_is_left_alone() {
    let d = lab("hermes");
    let h = d.display();
    for other in ["claude", "agy", "bun"] {
        stub(&d, other, "exit 1");
    }
    let says = |answer: &str| {
        stub(
            &d,
            "hermes",
            &format!(
                "case \"$*\" in --version) echo \"Hermes Agent v$(cat {h}/v) (2026.9.24) · stable\" ;; 'update --check') echo '→ Update channel: stable'; echo '{answer}' ;; update) echo 1.0.7 > {h}/v ;; esac"
            ),
        );
        std::fs::write(d.join("v"), "1.0.4\n").unwrap();
        let v = plugin(&d, "self-update/self-update.sh", &["check"]);
        let of = |k: &str| v[k].as_array().unwrap().iter().filter(|u| u["id"] == "hermes").cloned().collect::<Vec<_>>();
        (of("updates"), of("errors").len())
    };
    let row = serde_json::json!({"id": "hermes", "name": "Hermes Agent", "installed": "1.0.4", "available": "1.0.7"});
    assert_eq!(says("✓ Up to date with the latest release (stable v1.0.4)."), (vec![], 0));
    assert_eq!(
        says("→ Holding at this build: stable v1.0.7 predates the gateway runtime your sessions use."),
        (vec![], 0)
    );
    assert_eq!(
        says("✗ Could not resolve the stable source channel: no network"),
        (vec![], 1),
        "no answer is not up to date"
    );
    assert_eq!(says("→ Selected release available: stable v1.0.7 (364f6582025d)"), (vec![row], 0));
    assert_eq!(
        plugin(&d, "self-update/self-update.sh", &["update", "hermes"])["updated"],
        serde_json::json!(["hermes"])
    );
    // A JavaScript engine has the same name: never asked, never updated.
    stub(&d, "hermes", &format!("echo ran >> {h}/other; echo 'LLVM (http://llvm.org/):'"));
    let v = plugin(&d, "self-update/self-update.sh", &["update", "hermes"]);
    assert_eq!((v["updated"].as_array().unwrap().len(), v["failed"].as_array().unwrap().len()), (0, 0), "{v}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_podman_build_under_a_registry_name_is_not_a_download() {
    let code = "import sys; sys.path.insert(0, sys.argv[1]); import containers as c\n\
                d = ['ghcr.io/me/app@sha256:1']\n\
                img = {'RepoTags': ['ghcr.io/me/app:latest'], 'RepoDigests': d, 'Labels': {'io.buildah.version': '1.43'}}\n\
                assert c.built_here(img)\n\
                assert not c.built_here({**img, 'RepoDigests': d + ['ghcr.io/me/app@sha256:2']})\n\
                assert not c.built_here({**img, 'Labels': None})";
    let o = Command::new("python3")
        .args(["-B", "-c", code])
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/containers"))
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
}
