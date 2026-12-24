//! A setup restore of Flatpaks, Snaps and GNOME extensions. Stand-in tools that answer as the real ones did between two
//! fresh Fedora 45 desktops on 23.12.2026; nothing is installed.

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Lab(PathBuf);

impl Lab {
    fn new(tag: &str) -> Lab {
        let d = std::env::temp_dir().join(format!("penjing-restore-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("bin")).unwrap();
        std::fs::write(d.join("there"), "").unwrap();
        for t in ["bash", "cat", "grep", "sed", "awk", "tr", "tee", "dirname", "python3"] {
            let p =
                std::env::var("PATH").unwrap().split(':').map(|d| Path::new(d).join(t)).find(|p| p.is_file()).unwrap();
            std::os::unix::fs::symlink(p, d.join("bin").join(t)).unwrap();
        }
        Lab(d)
    }
    fn stub(&self, name: &str, body: &str) {
        use std::os::unix::fs::PermissionsExt;
        let f = self.0.join("bin").join(name);
        std::fs::write(&f, format!("#!/bin/bash\nL={}\n{body}\n", self.0.display())).unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    fn run(&self, plugin: &str, args: &[&str]) -> Value {
        let o = Command::new("bash")
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("plugins/{plugin}/{plugin}.sh")))
            .args(args)
            .env("HOME", &self.0)
            .env("PATH", self.0.join("bin"))
            .env("PENJING_SNAP_ROOT", &self.0)
            .output()
            .unwrap();
        let both = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
        serde_json::from_slice(&o.stdout).unwrap_or_else(|e| panic!("{e}: {both}"))
    }
    fn log(&self) -> String {
        std::fs::read_to_string(self.0.join("log")).unwrap_or_default()
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `list` and `info` know what is in the file `there`; an install writes down its command. "bad" cannot be installed.
fn snaps(lab: &Lab) {
    lab.stub(
        "snap",
        r#"case "$1" in
  list) grep -qx -- "$2" "$L/there" ;;
  info) [ "$2" != nowhere ] ;;
  install) shift; echo "install $*" >> "$L/log"
    for n in "$@"; do [ "$n" = --classic ] && continue
      if [ "$n" = bad ]; then printf 'error: cannot install "bad": no space\n       left on device\n' >&2; else echo "$n" >> "$L/there"; fi; done ;;
esac"#,
    );
}

#[test]
fn snaps_go_in_together_and_a_failure_has_snaps_own_reason() {
    let lab = Lab::new("snap");
    snaps(&lab);
    std::fs::create_dir_all(lab.0.join("snap")).unwrap();
    let v = lab.run("snap", &["restore", "one", "helm:classic", "two", "bad", "nowhere"]);
    assert_eq!(lab.log(), "install --classic helm\ninstall one two bad\ninstall bad\n", "one password for the three");
    assert_eq!(v["installed"], serde_json::json!(["helm:classic", "one", "two"]));
    assert_eq!(v["failed"][0]["id"], "bad");
    assert_eq!(v["failed"][0]["error"], "cannot install \"bad\": no space left on device");
}

/// snap refuses the whole command for one name: the others go in one by one. Not when it was the password.
#[test]
fn one_bad_snap_does_not_stop_the_others() {
    let lab = Lab::new("snap-batch");
    snaps(&lab);
    let refuse = |why: &str| {
        lab.stub(
            "snap",
            &format!(
                r#"case "$1" in
  list) grep -qx -- "$2" "$L/there" ;;
  info) true ;;
  install) shift; echo "install $*" >> "$L/log"; [ -t 0 ] || echo "no terminal" >> "$L/log"
    printf '\033[?25l\rprogress 1%%\r'
    case " $* " in *" bad "*) echo '{why}' >&2; exit 1 ;; esac
    for n in "$@"; do echo "$n" >> "$L/there"; echo "$n 1.0 installed"; done ;;
esac"#
            ),
        );
    };
    refuse("error: cannot install \"bad\": snap not found");
    let v = lab.run("snap", &["restore", "one", "bad", "two"]);
    assert_eq!(lab.log(), "install one bad two\ninstall one\ninstall bad\ninstall two\n", "in a terminal of its own");
    assert_eq!(v["installed"], serde_json::json!(["one", "two"]), "{v}");
    assert_eq!(v["failed"][0]["error"], "cannot install \"bad\": snap not found", "{v}");
    std::fs::write(lab.0.join("there"), "").unwrap();
    std::fs::write(lab.0.join("log"), "").unwrap();
    refuse("error: access denied (try with sudo)");
    let v = lab.run("snap", &["restore", "one", "bad"]);
    assert_eq!((lab.log().as_str(), v["failed"].as_array().unwrap().len()), ("install one bad\n", 2), "asked once");
}

#[test]
fn a_classic_snap_without_the_snap_folder_says_what_to_do() {
    let lab = Lab::new("classic");
    snaps(&lab);
    std::fs::create_dir_all(lab.0.join("var/lib/snapd/snap")).unwrap();
    let v = lab.run("snap", &["restore", "--dry-run", "one", "helm:classic"]);
    assert_eq!(v["install"], serde_json::json!(["one"]));
    assert_eq!(v["skipped"][0]["id"], "helm:classic");
    assert!(v["skipped"][0]["reason"].as_str().unwrap().contains("sudo ln -s /var/lib/snapd/snap /snap"), "{v}");
    assert_eq!(lab.log(), "", "a dry run installs nothing");
}

#[test]
fn an_extension_is_waited_for_and_each_answer_is_told() {
    let lab = Lab::new("ext");
    lab.stub("gnome-extensions", r#"cat "$L/there""#);
    // GNOME Shell answers once the user did; its helper org.gnome.Shell.Extensions breaks off before.
    lab.stub(
        "gdbus",
        r#"case "$*" in *"--dest org.gnome.Shell --object-path"*) ;; *) echo "Error: Remote peer disconnected" >&2; exit 1 ;; esac
[ "$1" = introspect ] && exit 0
u="${!#}"
case "$u" in
  yes@x) echo "$u" >> "$L/there"; echo "('successful',)" ;;
  no@x) echo "('cancelled',)" ;;
  *) echo "Error: GDBus.Error:org.gnome.Shell.Extensions.Error.InfoDownloadFailed: Unexpected response: Not Found" >&2; exit 1 ;;
esac"#,
    );
    let v = lab.run("gnome-extensions", &["restore", "yes@x", "no@x", "gone@x"]);
    assert_eq!(v["installed"], serde_json::json!(["yes@x"]));
    let why = |k: usize| v["failed"][k]["error"].as_str().unwrap().to_string();
    assert_eq!(why(0), "you chose Cancel in GNOME's dialog");
    assert!(why(1).contains("not on extensions.gnome.org"), "{v}");
}

#[test]
fn a_flatpak_remote_that_is_not_flathub_is_recorded_with_its_address() {
    let lab = Lab::new("flatpak");
    lab.stub(
        "flatpak",
        r#"case "$*" in
  "list --app"*) printf 'org.a.One\tflathub\tsystem\norg.b.Two\tflathub-beta\tuser\norg.c.Three\tmine\tuser\norg.d.Four\tfour-origin\tuser\n' ;;
  "remotes --system"*) printf 'flathub\thttps://dl.flathub.org/repo/\n' ;;
  "remotes --user"*) printf 'flathub-beta\thttps://dl.flathub.org/beta-repo/\nmine\thttps://dl.flathub.org/repo/\nfour-origin\t-\n' ;;
esac"#,
    );
    let v = lab.run("flatpak", &["snapshot"]);
    assert_eq!(
        v["items"],
        serde_json::json!(["system/flathub/org.a.One", "user/flathub-beta/org.b.Two", "user/mine/org.c.Three"])
    );
    let named: Vec<&str> = v["sources"].as_array().unwrap().iter().map(|s| s["name"].as_str().unwrap()).collect();
    assert_eq!(named, ["flathub-beta", "mine"], "Flathub under its own name is added by the restore: {v}");
    assert_eq!(
        v["sources"][0]["url"], "https://dl.flathub.org/beta-repo/flathub-beta.flatpakrepo",
        "the bare address has no signing key"
    );
}

fn penjing(home: &Path, args: &[&str]) -> (bool, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_penjing"))
        .args(args)
        .env_clear()
        .env("PATH", format!("{}:/usr/bin:/bin", home.join("bin").display()))
        .env("HOME", home)
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}

/// A snapshot can come from anybody: its dry run shows every place an app goes to, and a place that is no app's is not
/// taken. And a restore waits its turn like an update (review 24.12.2026).
#[test]
fn a_restore_shows_where_apps_go_and_takes_no_file_of_the_users() {
    let lab = Lab::new("places");
    let app = |id: &str, path: &str| {
        format!(
            "[[apps]]\nid = \"{id}\"\nbuiltin = false\nmanifest = \"\"\"\nid = \"{id}\"\nname = \"App\"\n[source]\ngithub = \"o/{id}\"\nasset = \".AppImage\"\n[install]\nkind = \"appimage\"\npath = \"{path}\"\nversion_file = \"~/Applications/{id}.version\"\nlink = \"sudo\"\n\"\"\"\n"
        )
    };
    let snap = lab.0.join("snap.toml");
    let text = format!(
        "format = 1\ncreated = \"x\"\nsystem = \"y\"\n{}{}",
        app("good", "~/Applications/Good.AppImage"),
        app("evil", "~/.bashrc")
    );
    std::fs::write(&snap, text).unwrap();
    std::fs::write(lab.0.join(".bashrc"), "mine").unwrap();
    let (ok, said) = penjing(&lab.0, &["setup", "restore", snap.to_str().unwrap(), "--dry-run"]);
    assert!(ok, "{said}");
    for shown in ["~/Applications/Good.AppImage", "~/Applications/good.version", "the command sudo"] {
        assert!(said.contains(shown), "{shown} is not in: {said}");
    }
    assert!(said.contains("skip     evil") && said.contains("no place for an app"), "{said}");
    let state = lab.0.join(".local/state/penjing");
    std::fs::create_dir_all(&state).unwrap();
    let busy = std::fs::File::create(state.join("busy.lock")).unwrap();
    busy.lock().unwrap();
    let (ok, said) = penjing(&lab.0, &["setup", "restore", snap.to_str().unwrap(), "-y"]);
    assert!(!ok && said.contains("already updating"), "{said}");
    assert_eq!(std::fs::read_to_string(lab.0.join(".bashrc")).unwrap(), "mine");
}

/// `apt remove` leaves a package's settings and its line in dpkg's list, with the version it had.
#[test]
fn a_removed_deb_is_not_installed() {
    let lab = Lab::new("deb");
    let apps = lab.0.join(".config/penjing/apps");
    std::fs::create_dir_all(&apps).unwrap();
    std::fs::write(
        apps.join("tool.toml"),
        "id = \"tool\"\nname = \"Tool\"\n[source]\ngithub = \"o/tool\"\nasset = \".deb\"\n[install]\nkind = \"deb\"\ndeb = \"tool\"\n",
    )
    .unwrap();
    for (state, version) in [("config-files", "null"), ("installed", "\"1.2.3\"")] {
        lab.stub("dpkg-query", &format!("case \"$*\" in *Status*) echo '{state} 1.2.3-1' ;; *) echo 1.2.3-1 ;; esac"));
        let (_, said) = penjing(&lab.0, &["plugin-github-release", "list"]);
        assert_eq!(said.contains(&format!("\"version\":{version}")), state == "installed", "{state}: {said}");
        assert_eq!(said.contains("1.2.3"), state == "installed", "{state}: {said}");
    }
}
