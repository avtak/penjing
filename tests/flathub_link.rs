//! `penjing add` with an app's Flathub page, or a GitHub project whose app is on Flathub. curl and flatpak are
//! stand-ins: no network, and nothing is installed.

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

struct Home(PathBuf);

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const PAGE: &str = "https://flathub.org/apps/dev.diegovsky.Riff";
const GITHUB: &str = "https://github.com/Riff-Developers/riff";

/// The last argument is the address. The entry on Flathub names the project's older GitHub name, as Riff's did.
const CURL: &str = r#"#!/bin/sh
for u in "$@"; do :; done
echo "$u" >> "$HOME/asked"
code='
200'
case "$u" in
  */api/v2/appstream/dev.diegovsky.Riff) printf '%s%s' '{"type":"desktop-application","name":"Riff","summary":"Stream Spotify","developer_name":"Diego Augusto","is_free_license":true,"project_license":"MIT","is_eol":false,"releases":[{"version":"26.12"}],"urls":{"homepage":"https://github.com/Diegovsky/riff"}}' "$code" ;;
  */api/v2/summary/dev.diegovsky.Riff) printf '%s%s' '{"arches":["x86_64","aarch64"],"download_size":29710333,"metadata":{"runtimeName":"GNOME 51","permissions":{"shared":["network"],"filesystems":["host"]}}}' "$code" ;;
  */api/v2/verification/dev.diegovsky.Riff/status) printf '%s%s' "$(cat "$HOME/verified")" "$code" ;;
  */api/v2/*) printf '{"detail":"App not found"}\n404' ;;
  */repos/Riff-Developers/riff/releases*) echo '[{"tag_name":"v19","assets":[{"name":"riff-x86_64.flatpak"},{"name":"riff-aarch64.flatpak"}]}]' ;;
  */repos/Riff-Developers/riff/readme) printf '{"content":"%s"}' "$(base64 < "$HOME/readme" | tr '\n' ' ')" ;;
  https://github.com/Diegovsky/riff) printf 'HTTP/2 200\n\nURL:%s' "$(cat "$HOME/renamed")" ;;
  *) exit 22 ;;
esac
"#;

const FLATPAK: &str = r#"#!/bin/sh
echo "$*" >> "$HOME/calls"
case "$*" in
  remotes*--system*) printf 'flathub\thttps://dl.flathub.org/repo/\n' ;;
  info*) [ -e "$HOME/there" ] ;;
  install*) : > "$HOME/there" ;;
esac
"#;

impl Home {
    fn new(name: &str) -> Home {
        let h = Home(std::env::temp_dir().join(format!("penjing-flathub-{name}-{}", std::process::id())));
        let _ = std::fs::remove_dir_all(&h.0);
        std::fs::create_dir_all(h.0.join("bin")).unwrap();
        for (prog, text) in [("curl", CURL), ("flatpak", FLATPAK), ("gh", "#!/bin/sh\nexit 1\n")] {
            let p = h.0.join("bin").join(prog);
            std::fs::write(&p, text).unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        h.write("verified", r#"{"verified":true,"method":"website","website":"diegovsky.dev"}"#);
        h.write("renamed", GITHUB);
        h.write("readme", &format!("# Riff\n<a href=\"{PAGE}\">Flathub</a>\n"));
        h
    }

    fn write(&self, name: &str, text: &str) {
        std::fs::write(self.0.join(name), text).unwrap();
    }

    fn run(&self, caller: &str, args: &[&str]) -> Output {
        let path = format!("{}:{}", self.0.join("bin").display(), std::env::var("PATH").unwrap_or_default());
        Command::new(env!("CARGO_BIN_EXE_penjing"))
            .args(args)
            .env("HOME", &self.0)
            .env("PATH", path)
            .env("PENJING_CALLER", caller)
            .env_remove("XDG_STATE_HOME")
            .env_remove("XDG_CONFIG_HOME")
            .env_remove("XDG_DATA_HOME")
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }

    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.0.join(name)).unwrap_or_default()
    }

    fn installs(&self) -> Vec<String> {
        self.read("calls").lines().filter(|l| l.starts_with("install")).map(String::from).collect()
    }
}

fn said(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr)
}

fn json(o: &Output) -> serde_json::Value {
    serde_json::from_slice(&o.stdout).unwrap_or_else(|e| panic!("{e}: {}", said(o)))
}

#[test]
fn a_flathub_page_is_shown_and_only_a_yes_installs_it() {
    let h = Home::new("page");
    let v = json(&h.run("window", &["add", PAGE, "--json"]));
    let a = &v["flathub"];
    assert_eq!((&a["name"], &a["verified"]), (&"Riff".into(), &"diegovsky.dev".into()), "{v}");
    assert_eq!(a["access"][0], "All your files, and most of the system's");
    assert!(a["blocked"].is_null() && a["installed"] == false);
    // --write without -y asks, and there is no terminal to ask on.
    assert!(!h.run("cli", &["add", PAGE, "--write"]).status.success());
    assert!(h.installs().is_empty());

    let o = h.run("window", &["add", PAGE, "--write", "-y"]);
    assert!(o.status.success() && said(&o).contains("Riff is installed"), "{}", said(&o));
    assert_eq!(h.installs(), ["install -y --system flathub dev.diegovsky.Riff"]);
    assert!(h.read(".local/state/penjing/history.jsonl").contains("installed dev.diegovsky.Riff from Flathub"));

    // Again: it is there, and nothing is installed twice.
    let o = h.run("window", &["add", PAGE, "--write", "-y"]);
    assert!(o.status.success() && said(&o).contains("installed already"), "{}", said(&o));
    assert_eq!(h.installs().len(), 1);
}

#[test]
fn a_github_project_leads_to_its_app_on_flathub_but_installs_nothing_itself() {
    let h = Home::new("github");
    let v = json(&h.run("window", &["add", GITHUB, "--json"]));
    assert_eq!(v["flathub"]["id"], "dev.diegovsky.Riff", "{v}");
    assert_eq!(v["notes"].as_array().unwrap().len(), 1, "the entry names the project by its older name: {v}");
    let o = h.run("cli", &["add", GITHUB, "--write", "-y"]);
    assert!(!o.status.success() && said(&o).contains(&format!("penjing add {PAGE} --write")), "{}", said(&o));
    assert!(h.installs().is_empty());
}

#[test]
fn an_entry_that_does_not_name_the_project_is_said() {
    let h = Home::new("other");
    h.write("renamed", "https://github.com/Diegovsky/riff");
    let v = json(&h.run("window", &["add", GITHUB, "--json"]));
    assert!(v["notes"][1].as_str().unwrap().contains("does not name Riff-Developers/riff"), "{v}");
}

#[test]
fn a_project_with_only_a_flatpak_file_says_so() {
    let h = Home::new("alone");
    h.write("readme", "# Riff\nNo link here.\n");
    let v = json(&h.run("window", &["add", GITHUB, "--json"]));
    let e = v["error"].as_str().unwrap();
    assert!(e.contains("only a Flatpak file") && !e.contains("no Linux file"), "{e}");
}

#[test]
fn an_unverified_maker_is_said_and_an_unknown_app_is_an_error() {
    let h = Home::new("unverified");
    h.write("verified", r#"{"verified":false,"method":"none"}"#);
    let o = h.run("cli", &["add", PAGE]);
    assert!(o.status.success() && said(&o).contains("Verified:  no"), "{}", said(&o));
    let v = json(&h.run("window", &["add", "https://flathub.org/apps/no.such.App", "--json"]));
    assert_eq!(v["error"], "Flathub has no app with the ID no.such.App.");
}

#[test]
fn an_agent_neither_installs_nor_suggests_from_flathub() {
    let h = Home::new("agent");
    let o = h.run("agent", &["add", PAGE, "--write", "-y"]);
    assert!(!o.status.success() && said(&o).contains("the user's"), "{}", said(&o));
    let o = h.run("agent", &["suggest", PAGE]);
    assert!(!o.status.success() && said(&o).contains("Flathub"), "{}", said(&o));
    assert!(h.installs().is_empty() && h.read("asked").is_empty());
}
