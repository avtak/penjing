//! Where penjing finds plugins: one that hides another of the same id is said so, and a plugin's state folder
//! follows XDG_STATE_HOME. Throwaway folders only.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn tmp(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("penjing-test-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn fake(dir: &Path, id: &str, script: &str) {
    use std::os::unix::fs::PermissionsExt;
    let d = dir.join(id);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("plugin.toml"), format!("contract = 1\nid = \"{id}\"\nname = \"{id}\"\nkind = \"care\"\nexec = \"run.sh\"\nsubcommands = [\"status\"]\n")).unwrap();
    std::fs::write(d.join("run.sh"), script).unwrap();
    std::fs::set_permissions(d.join("run.sh"), std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn penjing(home: &Path, path: &Path, args: &[&str]) -> (String, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_penjing"))
        .args(args)
        .env("HOME", home)
        .env("XDG_STATE_HOME", home.join("elsewhere"))
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("PENJING_PLUGIN_PATH", path)
        .env_remove("PENJING_CALLER")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    (String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned())
}

#[test]
fn a_plugin_that_hides_a_shipped_one_is_said_so() {
    let t = tmp("shadow");
    let home = t.join("home");
    // The plugins of the source checkout come last on the path: `power` there is hidden by this one.
    let mine = home.join(".config/penjing/plugins");
    fake(&mine, "power", "#!/bin/sh\necho '{}'\n");
    let (out, _) = penjing(&home, Path::new("/nonexistent"), &["plugins"]);
    assert!(out.contains("Note: power: the plugin in ~/.config/penjing/plugins/power replaces the one in "), "{out}");
    let (out, _) = penjing(&home, Path::new("/nonexistent"), &["plugins", "--json"]);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert!(v["shadowed"].as_array().unwrap().iter().any(|s| s["id"] == "power"), "{out}");
    let (out, _) = penjing(&home, Path::new("/nonexistent"), &["doctor"]);
    assert!(out.contains("note: power: the plugin in ~/.config/penjing/plugins/power replaces"), "{out}");
    // Without a plugin of the same id, nothing is said.
    let clean = tmp("noshadow");
    let (out, _) = penjing(&clean.join("home"), Path::new("/nonexistent"), &["plugins"]);
    assert!(!out.contains("Note:"), "{out}");
    let _ = std::fs::remove_dir_all(&t);
    let _ = std::fs::remove_dir_all(&clean);
}

#[test]
fn a_plugins_state_folder_follows_xdg_state_home() {
    let t = tmp("state");
    let home = t.join("home");
    let plugins = t.join("plugins");
    fake(&plugins, "statey", "#!/bin/sh\necho \"$PENJING_STATE\" > \"$HOME/state-was\"; echo '{\"settings\":[]}'\n");
    penjing(&home, &plugins, &["care"]);
    let got = std::fs::read_to_string(home.join("state-was")).unwrap();
    assert_eq!(got.trim(), home.join("elsewhere/penjing/statey").to_str().unwrap());
    let _ = std::fs::remove_dir_all(&t);
}
