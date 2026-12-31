//! Old locks of Chrome-based apps (Spotify, 31.12.2026): found only when they are dead, and moved to the Trash whole.

use serde_json::{Value, json};
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Home(PathBuf);

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn here() -> String {
    String::from_utf8(Command::new("uname").arg("-n").output().unwrap().stdout).unwrap().trim().to_string()
}

impl Home {
    fn new(name: &str) -> Home {
        let h = Home(std::env::temp_dir().join(format!("penjing-locks-{name}-{}", std::process::id())));
        let _ = std::fs::remove_dir_all(&h.0);
        std::fs::create_dir_all(&h.0).unwrap();
        h
    }

    /// An app's profile with the three links Chrome keeps, and a file of the user's beside them.
    fn profile(&self, place: &str, lock: &str, socket: &Path) -> PathBuf {
        let p = self.0.join(place);
        std::fs::create_dir_all(&p).unwrap();
        std::fs::write(p.join("prefs"), "mine").unwrap();
        for (name, to) in [
            ("SingletonLock", Path::new(lock)),
            ("SingletonCookie", Path::new("9772957550245496424")),
            ("SingletonSocket", socket),
        ] {
            symlink(to, p.join(name)).unwrap();
        }
        p
    }

    fn plugin(&self, exe: &str, args: &[&str]) -> Value {
        let o = Command::new("python3")
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins").join(exe))
            .args(args)
            .env("HOME", &self.0)
            .env_remove("XDG_DATA_HOME")
            .output()
            .unwrap();
        serde_json::from_slice(&o.stdout).unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&o.stderr)))
    }

    fn found(&self) -> Vec<String> {
        let v = self.plugin("app-locks/app_locks.py", &["clean", "--dry-run"]);
        v["items"].as_array().unwrap().iter().map(|i| i["name"].as_str().unwrap().to_string()).collect()
    }
}

const GONE: &str = "/tmp/org.chromium.Chromium.penjing-gone/SingletonSocket";

#[test]
fn only_a_dead_lock_of_another_computer_name_is_one() {
    let h = Home::new("find");
    h.profile(".var/app/com.spotify.Client/cache/spotify", "fedora.fritz.box-5", Path::new(GONE));
    // This computer's own: the app takes over by itself. No lock at all in a strange shape is judged.
    h.profile(".config/google-chrome", &format!("{}-11956", here()), Path::new(GONE));
    h.profile(".config/odd", "no number here", Path::new(GONE));
    // Another name, but something answers: the app runs, and the name changed while it did.
    let live = h.0.join("s");
    let _listens = std::os::unix::net::UnixListener::bind(&live).unwrap();
    h.profile(".config/BraveSoftware/Brave-Browser", "old-name-77", &live);
    assert_eq!(h.found(), ["Spotify cannot start"]);
    let v = h.plugin("health/health.py", &["status"]);
    let row = v["checks"].as_array().unwrap().iter().find(|c| c["id"] == "app-locks").unwrap().clone();
    assert_eq!(row["state"], "warn");
    assert!(row["detail"].as_str().unwrap().contains("fedora.fritz.box"), "{row}");
}

#[test]
fn the_links_go_to_the_trash_and_the_profile_stays() {
    if Command::new("gio").arg("--version").output().is_err() {
        return; // the plugin needs it
    }
    let h = Home::new("clean");
    let p = h.profile(".var/app/com.spotify.Client/cache/spotify", "fedora.fritz.box-5", Path::new(GONE));
    let id = "lock:.var/app/com.spotify.Client/cache/spotify";
    let v = h.plugin("app-locks/app_locks.py", &["clean", id, "lock:.config/other"]);
    assert_eq!(v["cleaned"], json!([id]), "{v}");
    assert_eq!(v["failed"].as_array().unwrap().len(), 1);
    for l in ["SingletonLock", "SingletonCookie", "SingletonSocket"] {
        assert!(p.join(l).symlink_metadata().is_err(), "{l}");
    }
    assert_eq!(std::fs::read_to_string(p.join("prefs")).unwrap(), "mine");
    assert!(h.found().is_empty());
}
