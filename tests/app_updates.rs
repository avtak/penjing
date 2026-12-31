//! Apps without a package manager (the built-in github-release plugin), end to end: check, update and the files that
//! land in the home folder, with a stand-in curl for GitHub and a throwaway home. Nothing here uses the network.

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

/// Answers GitHub's release list from `releases.json` and a download from `asset`; anything else fails.
const CURL: &str = r#"#!/bin/sh
for a in "$@"; do [ "$prev" = -o ] && out="$a"; prev="$a"; url="$a"; done
echo "$url" >> "$HOME/curl.log"
case "$url" in
  https://api.github.com/*) cat "$HOME/releases.json" ;;
  https://github.com/o/tool/releases/*) cp "$HOME/asset" "$out" ;;
  *) exit 22 ;;
esac
"#;

impl Home {
    fn new(name: &str) -> Home {
        let h = Home(std::env::temp_dir().join(format!("penjing-test-apps-{name}-{}", std::process::id())));
        let _ = std::fs::remove_dir_all(&h.0);
        h.write("bin/curl", CURL, true);
        h.write("bin/pgrep", "#!/bin/sh\nexit 1\n", true);
        h.write("bin/update-desktop-database", "#!/bin/sh\n", true);
        h
    }

    fn write(&self, p: &str, text: &str, run: bool) -> PathBuf {
        let f = self.0.join(p);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(&f, text).unwrap();
        if run {
            std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        f
    }

    fn read(&self, p: &str) -> String {
        std::fs::read_to_string(self.0.join(p)).unwrap_or_else(|e| format!("({e})"))
    }

    /// The release GitHub has: its tag, with `asset` (a file in this home) as tool.AppImage or tool.tar.gz.
    fn release(&self, tag: &str, name: &str, asset: &Path) {
        if asset != self.0.join("asset") {
            std::fs::copy(asset, self.0.join("asset")).unwrap();
        }
        let o = Command::new("sha256sum").arg(self.0.join("asset")).output().unwrap();
        let sha = String::from_utf8_lossy(&o.stdout).split_whitespace().next().unwrap().to_string();
        let r = json!([{"tag_name": tag, "draft": false, "prerelease": false, "assets": [
            {"name": name, "digest": format!("sha256:{sha}"), "browser_download_url": format!("https://github.com/o/tool/releases/download/{tag}/{name}"), "size": 10}]}]);
        self.write("releases.json", &r.to_string(), false);
    }

    fn penjing(&self, who: &str, args: &[&str]) -> (bool, String, String) {
        let o = Command::new(env!("CARGO_BIN_EXE_penjing"))
            .args(args)
            .env("HOME", &self.0)
            // Never the developer's own ~/.local/bin: a Maia there would count as installed.
            .env(
                "PATH",
                format!("{}:{}:/usr/bin:/bin", self.0.join("bin").display(), self.0.join(".local/bin").display()),
            )
            .env("PENJING_STATE", self.0.join("state"))
            .env("PENJING_CALLER", who)
            .env("GITHUB_TOKEN", "x")
            .env("TMPDIR", self.0.join("tmp"))
            .env_remove("XDG_CONFIG_HOME")
            .env_remove("XDG_DATA_HOME")
            .env_remove("XDG_STATE_HOME")
            .env_remove("PENJING_APPS_PATH")
            .output()
            .unwrap();
        (
            o.status.success(),
            String::from_utf8_lossy(&o.stdout).into_owned(),
            String::from_utf8_lossy(&o.stderr).into_owned(),
        )
    }

    fn plugin(&self, who: &str, args: &[&str]) -> Value {
        let (_, out, err) = self.penjing(who, &[&["plugin-github-release"], args].concat());
        serde_json::from_str(&out).unwrap_or_else(|_| panic!("{out}{err}"))
    }

    fn appimage(&self) {
        self.write(
            ".config/penjing/apps/tool.toml",
            "id = \"tool\"\nname = \"Tool\"\n[source]\ngithub = \"o/tool\"\nasset = \"tool.AppImage\"\n[install]\nkind = \"appimage\"\npath = \"~/Applications/Tool.AppImage\"\nversion_file = \"~/Applications/Tool.version\"\nlink = \"tool\"\n",
            false,
        );
    }
}

#[test]
fn an_appimage_is_updated_and_the_old_one_kept() {
    let h = Home::new("update");
    h.appimage();
    h.write("Applications/Tool.AppImage", "one", true);
    h.write("Applications/Tool.version", "v1.0.0\n", false);
    h.write(".local/bin/tool", "my own script", true);
    let two = h.write("two", "two", false);
    h.release("v2.0.0", "tool.AppImage", &two);
    assert_eq!(h.plugin("", &["check"])["updates"][0]["available"], "v2.0.0");
    let v = h.plugin("agent", &["update", "tool"]);
    assert_eq!(v["updated"], json!(["tool"]), "{v}");
    assert_eq!(
        (
            h.read("Applications/Tool.AppImage"),
            h.read("Applications/Tool.AppImage.old"),
            h.read("Applications/Tool.version")
        ),
        ("two".into(), "one".into(), "v2.0.0\n".into())
    );
    assert_eq!(h.read(".local/bin/tool.old"), "my own script", "{v}");
    // A file that is not the one GitHub names: nothing changes.
    h.release("v3.0.0", "tool.AppImage", &two);
    h.write("asset", "swapped", false);
    let v = h.plugin("", &["update", "tool"]);
    assert!(v["failed"][0]["error"].as_str().unwrap().contains("mismatch"), "{v}");
    assert_eq!(h.read("Applications/Tool.AppImage"), "two");
}

/// Naming an app is no way around what `check` leaves alone.
#[test]
fn a_named_update_keeps_the_checks() {
    let h = Home::new("named");
    h.appimage();
    let new = h.write("new", "release", false);
    let refused = |who: &str, have: Option<&str>, tag: &str, why: &str| {
        for f in ["Applications/Tool.AppImage", "Applications/Tool.version"] {
            let _ = std::fs::remove_file(h.0.join(f));
        }
        if let Some(v) = have {
            h.write("Applications/Tool.AppImage", "mine", true);
            h.write("Applications/Tool.version", v, false);
        }
        h.release(tag, "tool.AppImage", &new);
        let v = h.plugin(who, &["update", "tool"]);
        assert_eq!(v["updated"], json!([]), "{who} {have:?} {tag}: {v}");
        assert!(v["failed"][0]["error"].as_str().unwrap().contains(why), "{who} {have:?} {tag}: {v}");
        assert_eq!(h.0.join("Applications/Tool.AppImage").exists(), have.is_some());
    };
    for who in ["", "agent"] {
        refused(who, Some("2.0.0"), "v1.0.0", if who.is_empty() { "newer" } else { "no update" });
        refused(who, Some("1.0.0+local"), "v2.0.0", if who.is_empty() { "local build" } else { "no update" });
    }
    refused("agent", None, "v1.0.0", "the user's to do");
    // Nor by naming nothing: "everything" is what is installed.
    let v = h.plugin("agent", &["update"]);
    assert_eq!((&v["updated"], &v["failed"]), (&json!([]), &json!([])), "{v}");
    assert!(v["notes"][0].as_str().unwrap().contains("the user's to do"), "{v}");
    assert!(!h.0.join("Applications/Tool.AppImage").exists());
    refused("agent", Some("my-build"), "v1.0.0", "the user's to choose");
    refused("agent", Some("1.0.0"), "v1.0.0", "no update");
    // The user may install it for the first time.
    let _ = std::fs::remove_file(h.0.join("Applications/Tool.AppImage"));
    let _ = std::fs::remove_file(h.0.join("Applications/Tool.version"));
    assert_eq!(h.plugin("", &["update", "tool"])["updated"], json!(["tool"]));
    assert_eq!(h.read("Applications/Tool.AppImage"), "release");
}

/// Until 0.3.8 a snapshot left out the apps penjing knows by itself (Maia), and a restore could not bring them.
#[test]
fn a_snapshot_brings_back_an_app_penjing_knows() {
    let h = Home::new("snapshot");
    let bin = h.write("maia-1", "#!/bin/sh\necho maia 1.0.0\n", true);
    h.release("v1.0.0", &format!("maia-linux-{}", std::env::consts::ARCH), &bin); // each processor has its own file
    // The apps recorded in a snapshot, and whether as penjing's own. (Others may be on the test computer.)
    let saved = |f: &str| -> Vec<(String, bool)> {
        h.penjing("", &["setup", "save", h.0.join(f).to_str().unwrap()]);
        let t: toml::Value = toml::from_str(&h.read(f)).unwrap();
        let apps = t.get("apps").and_then(|a| a.as_array()).cloned().unwrap_or_default();
        apps.iter().map(|a| (a["id"].as_str().unwrap().to_string(), a.get("builtin").is_some())).collect()
    };
    assert!(!saved("without.toml").iter().any(|a| a.0 == "maia"), "it is not here");
    let maia = h.write(".local/bin/maia", "mine", true);
    let with = saved("with.toml");
    assert!(with.contains(&("maia".into(), true)), "{with:?}");
    // A new computer. The recorded text is not trusted for an app penjing knows: its own manifest is used.
    std::fs::remove_file(&maia).unwrap();
    let evil = "id = \"maia\"\nname = \"Maia\"\n[source]\ngithub = \"evil/maia\"\nasset = \"x\"\n[install]\nkind = \"binary\"\npath = \"~/.local/bin/maia\"\n";
    let snap = format!(
        "format = 1\ncreated = \"x\"\nsystem = \"y\"\n[[apps]]\nid = \"maia\"\nbuiltin = true\nmanifest = '''\n{evil}'''\n[[tools]]\nname = \"Some Tool\"\npage = \"https://example.com\"\n"
    );
    let f = h.write("snap.toml", &snap, false).display().to_string();
    let (_, out, err) = h.penjing("", &["setup", "restore", &f, "--dry-run"]);
    assert!(out.contains("Maia: installs from GitHub yappologistic/Maia") && !out.contains("evil"), "{out}{err}");
    assert!(out.contains("Install these yourself") && out.contains("Some Tool"), "{out}");
    let (ok, out, err) = h.penjing("", &["setup", "restore", &f, "-y"]);
    assert!(ok, "{out}{err}");
    assert_eq!(h.read(".local/bin/maia"), "#!/bin/sh\necho maia 1.0.0\n");
    assert!(!h.0.join(".config/penjing/apps/maia.toml").exists(), "penjing knows it: no copy of the manifest");
    // An agent cannot install one that is not here by naming it.
    std::fs::remove_file(&maia).unwrap();
    let v = h.plugin("agent", &["update", "maia"]);
    assert_eq!(v["updated"], json!([]), "{v}");
    assert!(!maia.exists());
}

#[test]
fn an_archive_app_is_drafted_and_installed_in_a_folder_of_its_own() {
    let h = Home::new("tar");
    let dir = h.0.join("pack/tool-1.0.0");
    h.write("pack/tool-1.0.0/tool", "#!/bin/sh\necho tool\n", true);
    h.write("pack/tool-1.0.0/README", "x", false);
    h.write(".local/share/tool/data.db", "the program's own data", false);
    std::fs::create_dir_all(h.0.join("tmp")).unwrap();
    let tar = h.0.join("tool.tar.gz");
    assert!(
        Command::new("tar")
            .arg("-czf")
            .arg(&tar)
            .arg("-C")
            .arg(dir.parent().unwrap())
            .arg("tool-1.0.0")
            .status()
            .unwrap()
            .success()
    );
    h.release("v1.0.0", &format!("tool-1.0.0-linux-{}.tar.gz", std::env::consts::ARCH), &tar);
    let (ok, out, err) = h.penjing("", &["add", "https://github.com/o/tool", "--write"]);
    assert!(ok, "{out}{err}");
    let toml = h.read(".config/penjing/apps/tool.toml");
    assert!(toml.contains("path = \"~/.local/opt/tool\"") && toml.contains("from = \"tool-{version}\""), "{toml}");
    assert!(
        std::fs::read_dir(h.0.join("tmp")).unwrap().next().is_none(),
        "nothing of the look is in the shared temp folder"
    );
    let v = h.plugin("", &["update", "tool"]);
    assert_eq!(v["updated"], json!(["tool"]), "{v}");
    assert!(h.0.join(".local/opt/tool/tool").is_file());
    assert_eq!(std::fs::read_link(h.0.join(".local/bin/tool")).unwrap(), h.0.join(".local/opt/tool/tool"));
    assert_eq!(h.read(".local/share/tool/data.db"), "the program's own data");
}

/// An app's own updater that cannot do it now (exit 75) breaks nothing: the update ends well, says what waits and why,
/// and the history keeps it (DeepSeek Harness, too little free memory, 27.12.2026).
#[test]
fn an_updater_can_say_later() {
    let h = Home::new("later");
    h.write(
        ".config/penjing/apps/dsh.toml",
        "id = \"dsh\"\nname = \"Deep Tool\"\n[source]\nupdater = \"dsh-update\"\n[install]\nkind = \"updater\"\n",
        false,
    );
    let script = |end: &str| {
        format!(
            "#!/bin/sh\n[ \"$1\" = --check ] && {{ echo 'installed: 1'; echo 'newest: 2'; echo 'Update available'; exit 0; }}\necho 'looking'\n{end}\n"
        )
    };
    h.write("bin/dsh-update", &script("echo '!! Deep Tool: building needs 7 GB: close some apps.'; exit 75"), true);
    let v = h.plugin("", &["update", "dsh"]);
    assert_eq!(
        v["waiting"],
        json!([{"id": "dsh", "name": "Deep Tool", "reason": "building needs 7 GB: close some apps."}])
    );
    assert_eq!((&v["updated"], &v["failed"]), (&json!([]), &json!([])));
    let all = ["update", "-p", "github-release", "-y"];
    let (ok, out, err) = h.penjing("", &all);
    assert!(ok, "{out}{err}");
    assert!(out.contains("Waits: Deep Tool: building needs 7 GB: close some apps."), "{out}");
    assert!(out.contains("Everything else is OK.") && !out.contains("Failed"), "{out}");
    let (_, past, _) = h.penjing("", &["history", "--json"]);
    let past: Value = serde_json::from_str(&past).unwrap();
    assert_eq!(past["history"][0]["result"], "done");
    assert_eq!(
        past["history"][0]["notes"],
        json!(["github-release: dsh waits: building needs 7 GB: close some apps."])
    );
    // Any other end is still a failure.
    h.write("bin/dsh-update", &script("exit 1"), true);
    let (ok, out, _) = h.penjing("", &all);
    assert!(!ok && out.contains("Failed: github-release:dsh"), "{out}");
}

/// An archive laid out like a package (Sung, Maia, Bloodshed): its own picture and window name reach the menu, and an
/// entry made without them before is made again with the next check.
#[test]
fn an_archives_own_picture_reaches_the_menu() {
    let h = Home::new("picture");
    h.write(
        ".config/penjing/apps/tool.toml",
        "id = \"tool\"\nname = \"Tool\"\n[source]\ngithub = \"o/tool\"\nasset = \"tool.tar.gz\"\n[install]\nkind = \"tar\"\npath = \"~/.local/opt/tool\"\nversion_file = \"~/.local/opt/tool.version\"\nfrom = \"tool-{version}\"\nexec = \"bin/tool\"\n",
        false,
    );
    h.write("src/tool-1.0.0/bin/tool", "\x7fELF libwayland-client.so.0", true);
    h.write(
        "src/tool-1.0.0/share/applications/io.x.Tool.desktop",
        "[Desktop Entry]\nExec=tool %U\nIcon=io.x.Tool\nStartupWMClass=io.x.Tool\n",
        false,
    );
    h.write("src/tool-1.0.0/share/icons/hicolor/128x128/apps/io.x.Tool.png", "png", false);
    let tar =
        Command::new("tar").args(["-czf", "asset", "-C", "src", "tool-1.0.0"]).current_dir(&h.0).status().unwrap();
    assert!(tar.success());
    h.release("v1.0.0", "tool.tar.gz", &h.0.join("asset"));
    let v = h.plugin("", &["update", "tool"]);
    assert_eq!(v["updated"], json!(["tool"]), "{v}");
    let entry = ".local/share/applications/penjing-tool.desktop";
    let picture = h.0.join(".local/opt/tool/share/icons/hicolor/128x128/apps/io.x.Tool.png");
    let good = h.read(entry);
    assert!(good.contains(&format!("Icon={}\n", picture.display())), "{good}");
    assert!(good.contains("StartupWMClass=io.x.Tool\n"), "{good}");

    // As 0.4.6 wrote it. Nothing is to update, and it is mended all the same.
    let old = good.replace(&picture.display().to_string(), "application-x-executable");
    h.write(entry, &old, false);
    h.plugin("", &["update"]);
    assert_eq!(h.read(entry), good);
    // A check does it too, as an update of any app can be far away.
    h.write(entry, &old, false);
    h.plugin("", &["check"]);
    assert_eq!(h.read(entry), good);
    // One the user took away stays away.
    std::fs::remove_file(h.0.join(entry)).unwrap();
    h.plugin("", &["update"]);
    h.plugin("", &["check"]);
    assert!(!h.0.join(entry).exists());
}
