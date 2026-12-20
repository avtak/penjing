//! plugins/startup on a throwaway home: switching an app off at login changes only the autostart entry, never a file
//! the entry links to.

use std::path::{Path, PathBuf};
use std::process::Command;

fn temp_home(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("penjing-test-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn startup(home: &Path, args: &[&str]) -> (bool, String) {
    let o = Command::new("bash")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/startup/startup.sh"))
        .args(args)
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("XDG_CONFIG_DIRS", home.join("xdg"))
        .env_remove("XDG_CURRENT_DESKTOP")
        .output()
        .unwrap();
    (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}

#[test]
fn switching_off_never_writes_through_a_link() {
    let home = temp_home("startup-link");
    let auto = home.join(".config/autostart");
    let apps = home.join(".local/share/applications");
    std::fs::create_dir_all(&auto).unwrap();
    std::fs::create_dir_all(&apps).unwrap();
    std::fs::create_dir_all(home.join("xdg/autostart")).unwrap();
    // The user's own entry is a link to the app's launcher: the launcher must stay as it is, or the app leaves the menu.
    let launcher = "[Desktop Entry]\nType=Application\nName=Notes\nExec=notes\n";
    std::fs::write(apps.join("notes.desktop"), launcher).unwrap();
    std::os::unix::fs::symlink(apps.join("notes.desktop"), auto.join("notes.desktop")).unwrap();
    // A system entry, and a user entry that is a dangling link: switching off must not create the link's target.
    std::fs::write(
        home.join("xdg/autostart/sync.desktop"),
        "[Desktop Entry]\nType=Application\nName=Sync\nExec=sync-app\n",
    )
    .unwrap();
    std::os::unix::fs::symlink(home.join("elsewhere.desktop"), auto.join("sync.desktop")).unwrap();

    for id in ["app:notes.desktop", "app:sync.desktop"] {
        let (ok, out) = startup(&home, &["set", id, "off"]);
        assert!(ok, "{id}: {out}");
    }
    assert_eq!(std::fs::read_to_string(apps.join("notes.desktop")).unwrap(), launcher, "the launcher was changed");
    assert!(!home.join("elsewhere.desktop").exists(), "a dangling link's target was created");
    for n in ["notes.desktop", "sync.desktop"] {
        let p = auto.join(n);
        assert!(!std::fs::symlink_metadata(&p).unwrap().file_type().is_symlink(), "{n} is still a link");
        assert!(std::fs::read_to_string(&p).unwrap().contains("Hidden=true"), "{n}");
    }
    let (ok, out) = startup(&home, &["status"]);
    assert!(ok, "{out}");
    let v: serde_json::Value = serde_json::from_str(out.trim()).unwrap();
    assert!(v["settings"].as_array().unwrap().iter().all(|s| s["value"] == false), "{v}");
    // On again: the entry is the user's own now, so it is switched back on in place; the launcher is still untouched.
    let (ok, out) = startup(&home, &["set", "app:notes.desktop", "on"]);
    assert!(ok, "{out}");
    assert_eq!(std::fs::read_to_string(apps.join("notes.desktop")).unwrap(), launcher);
    let _ = std::fs::remove_dir_all(&home);
}
