//! The projects plugin (plugins/projects) on a throwaway home: which environment each project uses and the other way
//! round. It is read-only; nothing here touches the real home.

use std::path::{Path, PathBuf};
use std::process::Command;

fn temp_home(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("penjing-test-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}

/// Runs a bash script inside the throwaway home; panics with its output when it fails.
fn sh(home: &Path, script: &str) {
    let o = Command::new("bash")
        .args(["-euo", "pipefail", "-c", script])
        .current_dir(home)
        .env("HOME", home)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@t")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@t")
        .output()
        .unwrap();
    assert!(
        o.status.success(),
        "script failed:\n{}\n{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
}

fn map(home: &Path) -> serde_json::Value {
    let py = Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/projects/projects.py");
    let o = Command::new("python3")
        .arg(py)
        .arg("map")
        .env("HOME", home)
        .env("PENJING_PROJECTS_ROOT", home)
        .output()
        .unwrap();
    assert!(o.status.success(), "map failed: {}", String::from_utf8_lossy(&o.stderr));
    serde_json::from_slice(&o.stdout).expect("one JSON object on stdout")
}

fn build(home: &Path) {
    sh(
        home,
        r##"
mkdir -p dev/a/.venv/lib/python3.10/site-packages/{foo-1.0.dist-info,bar-2.0.dist-info} dev/b
printf 'home = %s/.pyenv/versions/3.10.14/bin\nversion = 3.10.14\n' "$HOME" > dev/a/.venv/pyvenv.cfg
echo 18 > dev/a/.nvmrc
printf '[toolchain]\nchannel = "1.80.0"\n' > dev/b/rust-toolchain.toml
printf 'services:\n  db:\n    image: postgres:16\n  cache:\n    image: "redis:7"\n' > dev/b/compose.yaml
for p in a b; do git -C dev/$p init -q; git -C dev/$p add -A; git -C dev/$p commit -qm x; done
mkdir -p .pyenv/versions/3.10.14/bin .pyenv/versions/3.11.9/bin .nvm/versions/node/v18.20.4/bin .rustup/toolchains/1.80.0-x86_64-unknown-linux-gnu
echo 3.11.9 > .pyenv/version
mkdir -p .local/share/jupyter/kernels/python3
printf '{"argv": ["%s/.pyenv/versions/3.11.9/bin/python", "-m", "ipykernel"]}' "$HOME" > .local/share/jupyter/kernels/python3/kernel.json
"##,
    );
}

fn env<'a>(v: &'a serde_json::Value, label: &str) -> &'a serde_json::Value {
    v["environments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["label"].as_str().unwrap().contains(label))
        .unwrap_or_else(|| panic!("no env {label}: {v}"))
}

fn project<'a>(v: &'a serde_json::Value, name: &str) -> &'a serde_json::Value {
    v["projects"].as_array().unwrap().iter().find(|p| p["name"] == name).unwrap()
}

fn entry<'a>(p: &'a serde_json::Value, kind: &str) -> &'a serde_json::Value {
    p["envs"].as_array().unwrap().iter().find(|e| e["kind"] == kind).unwrap_or_else(|| panic!("no {kind} entry: {p}"))
}

#[test]
fn links_both_ways() {
    let home = temp_home("projects");
    build(&home);
    let v = map(&home);
    assert!(v["seconds"].as_f64().unwrap() < 10.0);
    assert_eq!(v["projects"].as_array().unwrap().len(), 2);
    let a = project(&v, "a");
    assert_eq!(a["remote"], false);
    let venv = entry(a, "venv");
    assert_eq!(venv["packages"], 2);
    assert_eq!(venv["label"], "Python 3.10 venv (.venv)");
    let py310 = env(&v, "3.10.14 (pyenv)");
    assert_eq!(venv["env"], py310["id"]);
    assert_eq!(py310["used_by"], serde_json::json!([format!("{}/dev/a", home.display())]));
    assert_eq!(py310["comes_back"], "pyenv install 3.10.14");
    assert_eq!(py310["default"], false);
    let py311 = env(&v, "3.11.9 (pyenv)");
    assert_eq!(py311["default"], true);
    assert_eq!(py311["users"], serde_json::json!(["Jupyter kernel python3"]));
    let node = env(&v, "18.20.4 (nvm)");
    assert_eq!(node["comes_back"], "nvm install 18.20.4");
    assert_eq!(node["used_by"].as_array().unwrap().len(), 1);
    let nvmrc = entry(a, "node");
    assert_eq!(nvmrc["label"], "Node 18 (.nvmrc)");
    assert_eq!(nvmrc["env"], node["id"]);
    let b = project(&v, "b");
    assert_eq!(entry(b, "compose")["label"], "Images: postgres:16, redis:7");
    let rust = env(&v, "1.80.0 (rustup)");
    assert_eq!(rust["comes_back"], "rustup toolchain install 1.80.0");
    assert_eq!(rust["used_by"].as_array().unwrap().len(), 1);
    assert_eq!(entry(b, "rust")["env"], rust["id"]);
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn leaves_out_what_it_cannot_read() {
    let home = temp_home("projects-none");
    sh(&home, "mkdir -p dev/c .pyenv/versions/3.9.1/bin; git -C dev/c init -q; echo 3.8 > dev/c/.python-version");
    let v = map(&home);
    assert!(project(&v, "c")["envs"][0]["env"].is_null());
    assert!(env(&v, "3.9.1 (pyenv)")["used_by"].as_array().unwrap().is_empty());
    let _ = std::fs::remove_dir_all(&home);
}
