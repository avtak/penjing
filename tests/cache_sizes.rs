//! The uv and pnpm cache rows: neither tool can say what a clean frees, so `bytes` stays null and `holds` carries
//! the cache folder's size. npm's row empties the whole cache, so its `bytes` is the folder's size. Stub tools on a throwaway home; nothing touches the real home.

use std::path::{Path, PathBuf};
use std::process::Command;

fn plugin(name: &str, file: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins").join(name).join(file)
}

fn temp_home(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("penjing-test-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn sh(home: &Path, script: &str) -> String {
    let o = Command::new("bash")
        .args(["-euo", "pipefail", "-c", script])
        .env("HOME", home)
        .env("PENJING_STATE", home.join("state"))
        .env("PENJING_APPS_PATH", home.join("apps"))
        .env_remove("XDG_DATA_HOME")
        .env_remove("XDG_CACHE_HOME")
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("UV_CACHE_DIR")
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&o.stdout).to_string();
    assert!(o.status.success(), "script failed:\n{out}\n{}", String::from_utf8_lossy(&o.stderr));
    out
}

/// Stub programs in $HOME/bin, answering only the one query the plugins ask. `with` lists the tools that exist.
fn stubs(home: &Path, with: &[&str]) -> String {
    let bin = home.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let h = home.display();
    let defs = [
        ("uv", format!("[ \"$1 $2\" = 'cache dir' ] && echo {h}/uvcache && exit 0; exit 1")),
        ("pnpm", format!("[ \"$1 $2\" = 'store path' ] && echo {h}/pnpmstore && exit 0; exit 1")),
        ("npm", format!("[ \"$1 $2 $3\" = 'config get cache' ] && echo {h}/npmcache && exit 0; exit 1")),
    ];
    for (name, body) in defs {
        if with.contains(&name) {
            let f = bin.join(name);
            std::fs::write(&f, format!("#!/bin/sh\n{body}\n")).unwrap();
            sh(home, &format!("chmod +x {}", f.display()));
        }
    }
    // Only the stubs and the system tools the plugins need; a real uv, pnpm or npm must not be found.
    let tools = home.join("tools");
    std::fs::create_dir_all(&tools).unwrap();
    for t in [
        "bash", "env", "du", "cut", "nice", "timeout", "numfmt", "python3", "ps", "sh", "cat", "dirname", "head",
        "sort", "tr", "find", "stat", "readlink",
    ] {
        let _ =
            sh(home, &format!("p=$(command -v {t} || true); [ -z \"$p\" ] || ln -sf \"$p\" {}/{t}", tools.display()));
    }
    format!("{h}/bin:{h}/tools")
}

fn fill(dir: &Path, bytes: usize) {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join("blob"), vec![0u8; bytes]).unwrap();
}

fn rows(home: &Path, path: &str, cmd: &str) -> Vec<serde_json::Value> {
    let out = sh(home, &format!("PATH='{path}' {cmd} clean --dry-run"));
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    let its = v["items"].as_array().unwrap().clone();
    for i in &its {
        assert!(i["bytes"].is_null() || i["id"] == "cache-npm", "{i}");
        let s = i["summary"].as_str().unwrap();
        assert!(!s.is_empty() && s.chars().count() <= 80, "summary: {i}");
    }
    its
}

/// du counts the folder itself (4096) on top of the files.
fn holds(i: &serde_json::Value) -> u64 {
    i["holds"].as_u64().unwrap_or_else(|| panic!("no holds: {i}"))
}

#[test]
fn uv_cache_holds_the_folder_size() {
    let home = temp_home("uvsize");
    let path = stubs(&home, &["uv"]);
    fill(&home.join("uvcache"), 3_000_000);
    let its = rows(&home, &path, &format!("bash {}", plugin("uv", "uv.sh").display()));
    assert_eq!(its.len(), 1);
    assert_eq!(its[0]["id"], "uv-cache");
    let h = holds(&its[0]);
    assert!((3_000_000..3_020_000).contains(&h), "{h}");
    // The size column says "up to"; the line does not repeat it.
    assert!(!its[0]["summary"].as_str().unwrap().contains("up to"), "{}", its[0]);
}

#[test]
fn uv_missing_tool_or_folder_gives_no_row() {
    let home = temp_home("uvnone");
    let path = stubs(&home, &[]);
    assert!(rows(&home, &path, &format!("bash {}", plugin("uv", "uv.sh").display())).is_empty());
    let path = stubs(&home, &["uv"]); // installed, but its folder does not exist
    assert!(rows(&home, &path, &format!("bash {}", plugin("uv", "uv.sh").display())).is_empty());
}

#[test]
fn pnpm_holds_and_npm_has_its_folder_size() {
    let home = temp_home("pnpmnpm");
    let path = stubs(&home, &["pnpm", "npm"]);
    fill(&home.join("pnpmstore"), 2_000_000);
    fill(&home.join("npmcache/_cacache"), 5_000_000);
    let its = rows(&home, &path, &format!("python3 {}", plugin("tool-caches", "tool_caches.py").display()));
    let get = |id: &str| its.iter().find(|i| i["id"] == id).unwrap_or_else(|| panic!("no {id}: {its:?}")).clone();
    let p = holds(&get("cache-pnpm"));
    assert!((2_000_000..2_020_000).contains(&p), "{p}");
    let npm = get("cache-npm");
    let n = npm["bytes"].as_u64().unwrap_or_else(|| panic!("npm's size is known: {npm}"));
    assert!((5_000_000..5_020_000).contains(&n), "{n}");
    assert_eq!(npm["default"], false, "emptying the whole npm cache is never ticked: {npm}");
}

#[test]
fn pnpm_and_npm_missing_give_no_row() {
    let home = temp_home("nopm");
    let path = stubs(&home, &[]);
    let its = rows(&home, &path, &format!("python3 {}", plugin("tool-caches", "tool_caches.py").display()));
    assert!(its.iter().all(|i| i["id"] != "cache-pnpm" && i["id"] != "cache-npm"), "{its:?}");
    let path = stubs(&home, &["pnpm", "npm"]); // installed, folders missing
    let its = rows(&home, &path, &format!("python3 {}", plugin("tool-caches", "tool_caches.py").display()));
    assert!(its.iter().all(|i| i["id"] != "cache-pnpm" && i["id"] != "cache-npm"), "{its:?}");
}
