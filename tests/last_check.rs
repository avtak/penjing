//! `penjing check --last`: what the last full check found, kept for the window's start. A penjing of its own in a
//! throwaway folder with one made-up source, so nothing of this computer is asked.

use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Lab(PathBuf);

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Lab {
    fn new(name: &str) -> Lab {
        let l = Lab(std::env::temp_dir().join(format!("penjing-lastcheck-{name}-{}", std::process::id())));
        let _ = std::fs::remove_dir_all(&l.0);
        let p = l.0.join("share/penjing/plugins/demo");
        std::fs::create_dir_all(&p).unwrap();
        std::fs::create_dir_all(l.0.join("bin")).unwrap();
        std::fs::create_dir_all(l.0.join("home")).unwrap();
        std::fs::copy(env!("CARGO_BIN_EXE_penjing"), l.0.join("bin/penjing")).unwrap();
        std::fs::write(
            p.join("plugin.toml"),
            "contract = 1\nid = \"demo\"\nname = \"Demo\"\nkind = \"packages\"\nexec = \"run.sh\"\nsubcommands = [\"check\"]\n",
        )
        .unwrap();
        std::fs::write(p.join("run.sh"), "#!/bin/sh\nexec cat \"$HOME/answer\"\n").unwrap();
        std::fs::set_permissions(p.join("run.sh"), std::fs::Permissions::from_mode(0o755)).unwrap();
        l.waiting(&["one"]);
        l
    }

    /// What the source will say: these updates wait.
    fn waiting(&self, ids: &[&str]) {
        let ups: Vec<Value> =
            ids.iter().map(|i| json!({"id": i, "name": i, "installed": "1", "available": "2"})).collect();
        std::fs::write(self.0.join("home/answer"), json!({"updates": ups, "errors": []}).to_string()).unwrap();
    }

    fn run(&self, args: &[&str]) -> Value {
        let home = self.0.join("home");
        let mut c = Command::new(self.0.join("bin/penjing"));
        c.args(args).arg("--json").env("HOME", &home).env("XDG_STATE_HOME", home.join("state"));
        c.env_remove("XDG_CONFIG_HOME").env_remove("XDG_DATA_HOME").env_remove("PENJING_PLUGIN_PATH");
        // The other test's fork may still hold the fresh copy open for a moment: "Text file busy".
        let mut out = c.output();
        for _ in 0..50 {
            if !out.as_ref().is_err_and(|e| e.kind() == std::io::ErrorKind::ExecutableFileBusy) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
            out = c.output();
        }
        let out = out.unwrap();
        serde_json::from_slice(&out.stdout).unwrap_or(Value::Null)
    }
}

fn ids(v: &Value) -> Vec<String> {
    let ups = v["plugins"][0]["result"]["updates"].as_array().cloned().unwrap_or_default();
    ups.iter().map(|u| u["id"].as_str().unwrap().to_string()).collect()
}

/// As if `f` had changed a moment after the check.
fn touch_later(f: &Path) {
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    let file = std::fs::OpenOptions::new().create(true).append(true).open(f).unwrap();
    file.set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(1)).unwrap();
}

#[test]
fn the_last_full_check_is_there_at_once() {
    let l = Lab::new("full");
    let none = l.run(&["check", "--last"]);
    assert_eq!((&none["checked"], &none["old"]), (&json!(0), &json!(true)), "nothing kept yet");
    l.run(&["check"]);
    let v = l.run(&["check", "--last"]);
    assert_eq!((ids(&v), &v["old"]), (vec!["one".to_string()], &json!(false)), "{v}");
    assert!(v["checked"].as_i64().unwrap() > 1_700_000_000);
    // Something changed here since (a job of penjing's, here): shown all the same, and old.
    touch_later(&l.0.join("home/state/penjing/history.jsonl"));
    let v = l.run(&["check", "--last"]);
    assert_eq!((ids(&v), &v["old"]), (vec!["one".to_string()], &json!(true)));
}

#[test]
fn one_source_takes_its_place_and_a_failure_does_not() {
    let l = Lab::new("one");
    l.run(&["check"]);
    let first = l.run(&["check", "--last"])["checked"].clone();
    l.waiting(&[]);
    l.run(&["check", "-p", "demo"]);
    let v = l.run(&["check", "--last"]);
    assert!(ids(&v).is_empty() && v["checked"] == first, "its new answer, the full check's time: {v}");
    l.waiting(&["two"]);
    l.run(&["remind", "check"]);
    assert_eq!(ids(&l.run(&["check", "--last"])), ["two"], "the top bar icon's check counts too");
    std::fs::remove_file(l.0.join("home/answer")).unwrap();
    l.run(&["check", "-p", "demo"]);
    assert_eq!(ids(&l.run(&["check", "--last"])), ["two"], "a source that did not answer keeps what it said");
}
