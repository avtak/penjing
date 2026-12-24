//! `penjing get ID` with a stand-in flatpak: nothing is installed, only what would be called is looked at.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Home(PathBuf);

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Home {
    /// `remotes`: what `flatpak remotes --system` prints. `works`: an install leaves the app there.
    fn new(name: &str, remotes: &str, works: bool) -> Home {
        let h = Home(std::env::temp_dir().join(format!("penjing-get-{name}-{}", std::process::id())));
        let _ = std::fs::remove_dir_all(&h.0);
        std::fs::create_dir_all(h.0.join("bin")).unwrap();
        let script = format!(
            "#!/bin/sh\necho \"$*\" >> {0}/calls\ncase \"$*\" in\n  remotes*--system*) printf '{remotes}' ;;\n  remotes*) ;;\n  \
             info*) [ -e {0}/there ] ;;\n  install*) {1} ;;\nesac\n",
            h.0.display(),
            if works {
                format!("touch {}/there", h.0.display())
            } else {
                "echo 'error: no space left' >&2; exit 1".into()
            }
        );
        std::fs::write(h.0.join("bin/flatpak"), script).unwrap();
        std::fs::set_permissions(h.0.join("bin/flatpak"), std::fs::Permissions::from_mode(0o755)).unwrap();
        h
    }

    fn get(&self, caller: &str, args: &[&str]) -> Output {
        let path = format!("{}:{}", self.0.join("bin").display(), std::env::var("PATH").unwrap_or_default());
        Command::new(env!("CARGO_BIN_EXE_penjing"))
            .arg("get")
            .args(args)
            .env("HOME", &self.0)
            .env("PATH", path)
            .env("PENJING_CALLER", caller)
            .env_remove("XDG_STATE_HOME")
            .env_remove("XDG_CONFIG_HOME")
            .env_remove("XDG_DATA_HOME")
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap()
    }

    fn installs(&self) -> Vec<String> {
        read(&self.0.join("calls")).lines().filter(|l| l.starts_with("install")).map(String::from).collect()
    }
}

fn read(p: &Path) -> String {
    std::fs::read_to_string(p).unwrap_or_default()
}

const FLATHUB: &str = "flathub\\thttps://dl.flathub.org/repo/\\n";

#[test]
fn an_app_from_flathub_is_installed_and_looked_for() {
    let h = Home::new("ok", FLATHUB, true);
    let o = h.get("", &["jitsi-meet", "-y"]);
    let said = String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success() && said.contains("Jitsi Meet is installed"), "{said}");
    assert_eq!(h.installs(), ["install -y --system flathub org.jitsi.jitsi-meet"]);
    let history = read(&h.0.join(".local/state/penjing/history.jsonl"));
    assert!(history.contains("org.jitsi.jitsi-meet from Flathub"), "{history}");
}

#[test]
fn nothing_is_installed_without_a_yes_or_for_an_agent() {
    let h = Home::new("no", FLATHUB, true);
    assert!(!h.get("", &["jitsi-meet"]).status.success(), "no terminal, no -y: no");
    let o = h.get("agent", &["jitsi-meet", "-y"]);
    assert!(!o.status.success() && String::from_utf8_lossy(&o.stderr).contains("the user's"));
    assert!(!h.get("", &["--json", "no-such-app"]).status.success());
    assert!(h.installs().is_empty());
}

#[test]
fn an_install_that_brings_nothing_is_not_called_done() {
    let h = Home::new("bad", FLATHUB, false);
    let o = h.get("", &["jitsi-meet", "-y"]);
    assert!(!o.status.success(), "{}", String::from_utf8_lossy(&o.stdout));
    assert!(String::from_utf8_lossy(&o.stderr).contains("was not installed"));
}

#[test]
fn a_false_flathub_is_refused() {
    let h = Home::new("false", "flathub\\thttps://example.com/repo/\\n", true);
    let o = h.get("", &["jitsi-meet", "-y"]);
    assert!(!o.status.success() && String::from_utf8_lossy(&o.stderr).contains("example.com"));
    assert!(h.installs().is_empty());
}

#[test]
fn an_agent_reads_the_list_and_cannot_install_from_it() {
    let h = Home::new("agent", FLATHUB, true);
    let read = |caller: &str| -> serde_json::Value {
        serde_json::from_slice(&h.get(caller, &["--json"]).stdout).expect("a JSON list")
    };
    let app =
        |v: &serde_json::Value| v["apps"].as_array().unwrap().iter().find(|a| a["id"] == "gimp").cloned().unwrap();
    let (window, agent) = (app(&read("window")), app(&read("agent")));
    assert!(agent.get("icon").is_none() && window.get("icon").is_some(), "{agent} {window}");
    assert_eq!((&agent["name"], &agent["by"]), (&window["name"], &window["by"]));
    assert!(h.installs().is_empty());
}

/// Installed with npm before its folder was on PATH: there already, not a failed install (review 24.12.2026).
#[test]
fn an_app_npm_has_already_is_no_failure() {
    let h = Home::new("npm", "", true);
    let npm = "#!/bin/sh\necho \"$*\" >> $HOME/calls\ncase \"$1\" in ls) echo '{\"dependencies\":{\"@openai/codex\":{\"version\":\"1.0.0\"}}}' ;; esac\n";
    std::fs::write(h.0.join("bin/npm"), npm).unwrap();
    std::fs::set_permissions(h.0.join("bin/npm"), std::fs::Permissions::from_mode(0o755)).unwrap();
    if std::env::var("PATH").unwrap_or_default().split(':').any(|d| Path::new(d).join("codex").exists()) {
        return; // it is on this computer's own PATH, so Penjing finds it there
    }
    let o = h.get("", &["codex", "-y"]);
    let said = String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success() && said.contains("Codex CLI is installed already"), "{said}");
    assert!(h.installs().is_empty());
}
