//! The temporary files cleanup, on a throwaway home with a temporary folder of its own: only folders of a known name go,
//! never a link, one in use, or a build that is still fresh.

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Home(PathBuf);

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Home {
    fn new(name: &str) -> Home {
        let h = Home(std::env::temp_dir().join(format!("penjing-test-temp-{name}-{}", std::process::id())));
        let _ = std::fs::remove_dir_all(&h.0);
        std::fs::create_dir_all(h.0.join("tmp")).unwrap();
        h
    }

    /// A folder with 11 MB in it, last changed `ago` ("now", "2 hours ago").
    fn fill(&self, name: &str, ago: &str) -> PathBuf {
        let d = self.0.join(name);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("blob"), vec![0u8; 11 << 20]).unwrap();
        for p in [d.join("blob"), d.clone()] {
            assert!(Command::new("touch").args(["-d", ago]).arg(p).status().unwrap().success());
        }
        d
    }

    fn ask(&self, tmpdir: &Path, args: &[&str]) -> Value {
        let o = Command::new("python3")
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/temp-files/temp_files.py"))
            .arg("clean")
            .args(args)
            .env("HOME", &self.0)
            .env("TMPDIR", tmpdir)
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        serde_json::from_slice(&o.stdout).unwrap()
    }

    fn offered(&self) -> Vec<Value> {
        self.ask(&self.0.join("tmp"), &["--dry-run"])["items"].as_array().unwrap().clone()
    }
}

fn row<'a>(items: &'a [Value], id: &str) -> Option<&'a Value> {
    items.iter().find(|i| i["id"] == id)
}

#[test]
fn only_known_folders_are_offered_and_cleaned() {
    let h = Home::new("known");
    let node = h.fill("tmp/node-compile-cache", "now");
    let mine = h.fill("tmp/my-work", "2 hours ago");
    let near = h.fill("tmp/node-compile-cache-notes", "2 hours ago");
    let theirs = h.fill("elsewhere", "2 hours ago");
    std::os::unix::fs::symlink(&theirs, h.0.join("tmp/metro-cache")).unwrap();
    let items = h.offered();
    assert_eq!(items.len(), 1, "{items:?}");
    let i = row(&items, "temp-node").unwrap();
    assert!(i["permanent"] == true && i["default"] == false, "never ticked by itself: {i}");
    assert!(i["bytes"].as_u64().unwrap() >= 11 << 20 && i["summary"].as_str().unwrap().len() <= 80, "{i}");
    for k in ["advice", "from", "lose", "back"] {
        assert!(i[k].as_str().is_some_and(|x| !x.is_empty()), "{k}: {i}");
    }
    let tmp = h.0.join("tmp");
    assert_eq!(h.ask(&tmp, &[])["cleaned"], serde_json::json!([]), "no names: nothing");
    let v = h.ask(&tmp, &["temp-node", "temp-metro", "my-work"]);
    assert_eq!(v["cleaned"], serde_json::json!(["temp-node"]));
    assert_eq!(v["failed"].as_array().unwrap().len(), 2, "{v}");
    assert!(!node.exists() && mine.exists() && near.exists() && theirs.join("blob").exists());
}

#[test]
fn what_is_in_use_or_fresh_stays() {
    let h = Home::new("busy");
    let node = h.fill("tmp/node-compile-cache", "2 hours ago");
    let build = h.fill("tmp/go-build123", "now");
    let mut user = Command::new("sleep").arg("60").current_dir(&node).spawn().unwrap();
    let items = h.offered();
    let status = |id: &str| row(&items, id).unwrap()["status"].as_str().unwrap_or("").to_string();
    let (used, fresh) = (status("temp-node"), status("temp-go"));
    let v = h.ask(&h.0.join("tmp"), &["temp-node", "temp-go"]);
    let _ = user.kill();
    let _ = user.wait();
    assert_eq!(used, "in use now");
    // "go is running" on a computer where someone builds with Go meanwhile.
    assert!(fresh == "used in the last hour" || fresh == "go is running", "{fresh}");
    assert_eq!(v["cleaned"], serde_json::json!([]), "{v}");
    assert!(node.exists() && build.exists());
}

/// TMPDIR can be set to anything: a folder that holds the home folder is no temporary folder.
#[test]
fn home_is_never_a_temporary_folder() {
    let h = Home::new("home");
    h.fill("node-compile-cache", "2 hours ago");
    for place in [h.0.as_path(), h.0.parent().unwrap()] {
        assert_eq!(h.ask(place, &["--dry-run"])["items"], serde_json::json!([]));
        assert_eq!(h.ask(place, &["temp-node"])["cleaned"], serde_json::json!([]));
    }
    assert!(h.0.join("node-compile-cache").exists());
}
