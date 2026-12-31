//! Apps that lpf builds on this computer (plugins/lpf), with a stand-in `lpf` and `rpm`. The stand-in ends as the real one
//! did on Fedora 45 (31.12.2026): with an error code and "Terminated", also after a success.

use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

/// A build file holds the lines rpm would print for it; `installed` those of what is installed.
const RPM: &str = r#"#!/bin/sh
if [ "$1" = --specfile ]; then cat "$2"; exit 0; fi
shift
for n in "$@"; do
  [ "$n" != --qf ] || break
  grep "^$n	" "$L/installed" || echo "package $n is not installed"
done
"#;

/// `answer`: what the user does in lpf's windows.
const LPF: &str = r#"#!/bin/sh
echo "$*" >> "$L/calls"
say() { printf %s "$1" > "$L/var/packages/$2/state"; }
echo "(zenity:7401): Gdk-WARNING **: 18:07:52.914: Failed to read portal settings" >&2
case "$1 $(cat "$L/answer")" in
  "reset "*) say approve-wait "$2"; exit 0 ;;
  "update no") say not-approved "$2" ;;
  "update breaks") say failed "$2" ;;
  "update closes") say OK "$2" ;;
  "update offline") say build-wait "$2"; while :; do echo "$2: build errors"; sleep 0.05; done ;;
  # Its progress window stays open until someone closes it.
  "update yes") cat "$L/data/packages/$2/$2.spec" > "$L/installed"; say OK "$2"
    echo "$2: install completed, no errors"; echo "$2: exiting"; [ -z "$PYTHONUNBUFFERED" ] || sleep 600 ;;
  *) echo "$2: install completed, no errors"; cat "$L/data/packages/$2/$2.spec" > "$L/installed"; say OK "$2" ;;
esac
echo "Terminated                 lpf-update"
exit 83
"#;

struct Lab(PathBuf);

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Lab {
    /// A builder of `player` 2.0, in `state`; `installed`: the version of player that is there.
    fn new(name: &str, state: &str, installed: Option<&str>) -> Lab {
        let l = Lab(std::env::temp_dir().join(format!("penjing-lpf-{name}-{}", std::process::id())));
        let _ = std::fs::remove_dir_all(&l.0);
        for d in ["bin", "data/packages/player", "var/packages/player", "var/rpms/player"] {
            std::fs::create_dir_all(l.0.join(d)).unwrap();
        }
        for (f, text) in [("rpm", RPM), ("lpf", LPF)] {
            let f = l.0.join("bin").join(f);
            std::fs::write(&f, text).unwrap();
            std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        l.write("data/packages/player/player.spec", "player\t2.0-1.fc45\nplayer-fonts\t2.0-1.fc45\n");
        l.write("var/packages/player/state", state);
        l.write("installed", &installed.map(|v| format!("player\t{v}\n")).unwrap_or_default());
        l.write("answer", "yes");
        l
    }

    fn write(&self, f: &str, text: &str) {
        std::fs::write(self.0.join(f), text).unwrap();
    }

    fn calls(&self) -> String {
        std::fs::read_to_string(self.0.join("calls")).unwrap_or_default()
    }

    /// The plugin's answer, and what it wrote in the log.
    fn ask(&self, args: &[&str], group: &str, display: bool) -> (Value, String) {
        let mut c = Command::new("python3");
        c.arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/lpf/lpf.py"))
            .args(args)
            .env("L", &self.0)
            .env("LPF_DATA", self.0.join("data"))
            .env("LPF_VAR", self.0.join("var"))
            .env("PENJING_LPF_GROUP", group)
            .env("HOME", self.0.join("home"))
            .env("PENJING_MENU_SYSTEM_DIRS", self.0.join("menu"))
            .env("PATH", format!("{}:/usr/bin:/bin", self.0.join("bin").display()))
            .env_remove("DISPLAY");
        if display {
            c.env("DISPLAY", ":none");
        }
        let o = c.output().unwrap();
        let log = String::from_utf8_lossy(&o.stderr).into_owned();
        (serde_json::from_slice(&o.stdout).unwrap_or_else(|_| panic!("{log}")), log)
    }

    /// As a member of lpf's group: the group is this user's own, whatever its name is.
    fn run(&self, args: &[&str]) -> Value {
        self.ask(args, &own_group(), true).0
    }

    fn waits(&self) -> Value {
        self.run(&["check"])["updates"].clone()
    }
}

fn own_group() -> String {
    let o = Command::new("id").arg("-gn").output().unwrap();
    String::from_utf8(o.stdout).unwrap().trim().to_string()
}

#[test]
fn an_app_waits_when_its_builder_makes_another_version() {
    let row = |have: Value| json!([{"id": "player", "name": "player", "installed": have, "available": "2.0-1.fc45"}]);
    let l = Lab::new("waits", "OK", Some("1.0-1.fc45"));
    assert_eq!(l.waits(), row("1.0-1.fc45".into()));
    let v = l.run(&["list"]);
    assert_eq!(v["items"][0]["covers"], json!(["player", "player-fonts"]), "coverage does not name them");
    l.write("installed", "player\t2.0-1.fc45\n");
    assert_eq!(l.waits(), json!([]), "a second package that was not chosen is no update");
    // Its builder is new: the app is not here yet.
    l.write("installed", "");
    l.write("var/packages/player/state", "approve-wait");
    assert_eq!(l.waits(), row(Value::Null));
    // Built once and taken off again: not offered for ever.
    l.write("var/packages/player/state", "OK");
    assert_eq!(l.waits(), json!([]));
    assert_eq!(l.calls(), "", "a check never starts lpf: outside its group even `lpf state` opens a window");
    l.write("data/packages/player/player.spec", "");
    assert!(l.run(&["check"])["errors"][0]["error"].as_str().unwrap().contains("rpm gave no reason"));
    std::fs::remove_dir_all(l.0.join("data/packages/player")).unwrap();
    assert_eq!(l.run(&["detect"]), json!({"present": false}));
}

#[test]
fn a_build_is_looked_for_afterwards() {
    let l = Lab::new("build", "build-wait", Some("1.0-1.fc45"));
    // Offline, the real one starts its build again without end.
    let bad =
        [("no", "licence"), ("breaks", "lpf log player"), ("closes", "closed before the end"), ("offline", "online?")];
    for (answer, why) in bad {
        l.write("answer", answer);
        let v = l.run(&["update", "player"]);
        assert_eq!(v["updated"], json!([]));
        assert!(v["failed"][0]["error"].as_str().unwrap().contains(why), "{answer}: {v}");
    }
    l.write("answer", "yes");
    let (v, log) = l.ask(&["update"], &own_group(), true);
    assert_eq!((&v["updated"], &v["failed"]), (&json!(["player"]), &json!([])), "{log}");
    assert!(v["notes"][0].as_str().unwrap().starts_with("Restart player"), "{v}");
    assert!(log.contains("no errors") && !log.contains("WARNING") && !log.contains("Terminated"), "{log}");
    assert_eq!(l.run(&["update", "player", "--all"])["failed"].as_array().unwrap().len(), 2);
    assert!(!l.calls().contains("--all"), "{}", l.calls());
}

#[test]
fn a_package_built_before_is_installed_and_an_old_one_built_again() {
    let l = Lab::new("built", "install-wait", None);
    l.write("var/rpms/player/player-2.0-1.fc45.x86_64.rpm", "");
    assert_eq!(l.run(&["update", "player"])["updated"], json!(["player"]));
    assert_eq!(l.calls(), "install player\n");
    let l = Lab::new("stale", "install-wait", None);
    l.write("var/rpms/player/player-1.0-1.fc45.x86_64.rpm", "");
    assert_eq!(l.run(&["update", "player"])["updated"], json!(["player"]));
    assert_eq!(l.calls(), "reset player\nupdate player\n");
}

#[test]
fn without_the_group_or_a_display_it_says_what_to_do() {
    let l = Lab::new("group", "build-wait", None);
    let (v, _) = l.ask(&["update", "player"], "penjing-no-such-group", true);
    assert!(v["failed"][0]["error"].as_str().unwrap().contains("penjing-no-such-group"), "{v}");
    let l = Lab::new("display", "build-wait", None);
    let (v, _) = l.ask(&["update", "player"], &own_group(), false);
    assert!(v["failed"][0]["error"].as_str().unwrap().contains("lpf update player"), "{v}");
    assert_eq!(l.calls(), "");
}

/// lpf's own icons in the app menu: hidden with a file of the user's, never by touching lpf's, and shown again.
#[test]
fn lpfs_icons_are_hidden_and_come_back() {
    let l = Lab::new("menu", "OK", Some("2.0-1.fc45"));
    let (system, home) = (l.0.join("menu"), l.0.join("home"));
    let mine = home.join(".local/share/applications");
    std::fs::create_dir_all(&system).unwrap();
    std::fs::create_dir_all(&mine).unwrap();
    for n in ["lpf", "lpf-gui", "lpf-player", "player"] {
        std::fs::write(system.join(format!("{n}.desktop")), format!("[Desktop Entry]\nName={n}\nExec=/usr/bin/{n}\n"))
            .unwrap();
    }
    let ask = |args: &[&str]| {
        let o = Command::new("python3")
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/lpf-menu/lpf_menu.py"))
            .args(args)
            .env("HOME", &home)
            .env_remove("XDG_DATA_HOME")
            .env_remove("XDG_CONFIG_HOME")
            .env("LPF_DATA", l.0.join("data"))
            .env("PENJING_MENU_SYSTEM_DIRS", &system)
            .output()
            .unwrap();
        serde_json::from_slice::<Value>(&o.stdout).unwrap_or(Value::Null)
    };
    let there = || {
        let mut v: Vec<String> =
            std::fs::read_dir(&mine).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
        v.sort();
        v
    };
    let on = || ask(&["status"])["settings"][0]["value"].clone();
    assert_eq!((ask(&["detect"]), on()), (json!({"present": true}), json!(false)));
    // A builder came: hidden, and said once. The app itself is not lpf's icon.
    assert!(ask(&["set", "lpf-icons", "new"])["notes"][0].as_str().unwrap().contains("Preferences"));
    assert_eq!(
        (there(), on()),
        (vec!["lpf-gui.desktop".into(), "lpf-player.desktop".into(), "lpf.desktop".into()], json!(true))
    );
    let text = std::fs::read_to_string(mine.join("lpf.desktop")).unwrap();
    assert_eq!(text, "[Desktop Entry]\nNoDisplay=true\nX-Penjing-Hidden=true\nName=lpf\nExec=/usr/bin/lpf\n");
    assert_eq!(ask(&["set", "lpf-icons", "new"])["notes"], json!([]));
    // The user wants them: they are back, and the next build leaves them.
    ask(&["set", "lpf-icons", "off"]);
    assert_eq!((there(), on()), (vec![], json!(false)));
    assert_eq!((ask(&["set", "lpf-icons", "new"])["notes"].clone(), there()), (json!([]), vec![]));
    // A file of the user's own is never touched.
    std::fs::write(mine.join("lpf.desktop"), "[Desktop Entry]\nName=Mine\n").unwrap();
    assert_eq!(ask(&["set", "lpf-icons", "on"]), Value::Null, "one still shows, and it says so");
    ask(&["set", "lpf-icons", "off"]);
    assert_eq!(there(), ["lpf.desktop"]);
}
