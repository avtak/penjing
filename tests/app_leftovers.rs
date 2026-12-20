//! The app-leftovers plugin on a throwaway home: what it offers (only apps proven gone), what it keeps, and that cleaning
//! moves exactly one folder to the throwaway Trash. Package managers are PATH stubs; the logs and Penjing's history are
//! fake files named by the plugin's test hooks. Nothing here touches the real home.

use std::path::{Path, PathBuf};
use std::process::Command;

fn exe() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/app-leftovers/app_leftovers.py")
}

fn temp_home(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("penjing-test-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn which(tool: &str) -> String {
    let o = Command::new("bash").args(["-c", &format!("command -v {tool}")]).output().unwrap();
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

/// Runs a bash script in the throwaway home. `plugin` is set so `$PLUGIN clean ...` runs with only the stubs on PATH.
fn sh(home: &Path, script: &str) -> String {
    let stubs = home.join("stubs");
    let o = Command::new("bash")
        .args(["-euo", "pipefail", "-c", script])
        .current_dir(home)
        .env("HOME", home)
        .env("PENJING_IN_CONTAINER", "0")
        .env("PENJING_APPS_PATH", home.join("apps"))
        .env("PENJING_LEFTOVERS_LOGS", home.join("logs"))
        .env("PENJING_LEFTOVERS_HISTORY", home.join("history.json"))
        .env("PLUGIN_PATH", &stubs)
        .env("PY", which("python3"))
        .env("PLUGIN", exe())
        .env_remove("XDG_DATA_HOME")
        .env_remove("XDG_CACHE_HOME")
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("XDG_DATA_DIRS")
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&o.stdout).to_string();
    assert!(o.status.success(), "script failed:\n{out}\n{}", String::from_utf8_lossy(&o.stderr));
    out
}

/// A home with stubs for the package managers and every kind of folder the plugin must judge.
fn world(tag: &str) -> PathBuf {
    let home = temp_home(tag);
    let (du, nice, gio) = (which("du"), which("nice"), which("gio"));
    sh(
        &home,
        &format!(
            r#"
        mkdir -p stubs logs apps
        for t in "{du}" "{nice}" "{gio}" "$PY"; do ln -s "$t" stubs/$(basename "$t"); done
        printf '#!/bin/sh\nwhile read -r l; do echo "$l"; done < "$HOME/stub-rpm"\n' > stubs/rpm
        printf '#!/bin/sh\nexit 0\n' > stubs/flatpak
        chmod +x stubs/rpm stubs/flatpak
        printf 'keepme\nkeep-pkg\nbash\n' > stub-rpm
        NOW=$(date +%s); REMOVED=$(date -d '100 days ago' '+%Y-%m-%d %H:%M:%S')
        {{
          for p in oldapp freshapp keepme gnome-thing dconf gitapp linkapp busyapp; do
            printf 'Transaction ID : 5\nBegin time     : %s\nPackages altered:\n  Action Package Reason Repository\n  Remove %s-0:1.0-1.x86_64   User   @System\n\n' "$REMOVED" "$p"
          done
        }} > logs/dnf-history.txt
        echo '{{"history":[{{"command":["uninstall","system:deno"],"notes":["uninstall system:deno: removed (deno)"],"result":"done","unix":'$(date -d '100 days ago' +%s)'}}]}}' > history.json
        mkdir -p .cache/oldapp .config/oldapp .local/share/oldapp .cache/freshapp .cache/keepme .cache/keep-pkg \
                 .cache/gnome-thing .config/dconf .cache/mystery .cache/gitapp/.git .cache/busyapp .deno .config/other
        for d in oldapp freshapp keepme gnome-thing mystery gitapp busyapp; do echo data > .cache/$d/f; done
        echo data > .config/oldapp/settings; echo data > .local/share/oldapp/db; echo x > .cache/keep-pkg/f
        echo x > .config/dconf/user; echo x > .deno/f; echo x > .config/other/f
        echo x > .cache/gitapp/.git/HEAD
        mkdir -p realtarget && ln -s "$HOME/realtarget" .cache/linkapp
        cp "$(command -v sleep)" busyapp-sleep
        # everything is 200 days old, except freshapp (yesterday)
        find .cache .config .local .deno -mindepth 0 -exec touch -h -d '200 days ago' {{}} +
        touch -d '1 day ago' .cache/freshapp/f .cache/freshapp
    "#
        ),
    );
    home
}

fn items(home: &Path) -> Vec<serde_json::Value> {
    let out =
        sh(home, r#"PATH="$PLUGIN_PATH" "$PY" "$PLUGIN" clean --dry-run 2>"$HOME/kept.log"; cat "$HOME/kept.log" >&2"#);
    eprintln!("{}", std::fs::read_to_string(home.join("kept.log")).unwrap_or_default());
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    let its = v["items"].as_array().unwrap().clone();
    for i in &its {
        let sum = i["summary"].as_str().unwrap_or_else(|| panic!("no summary: {i}"));
        assert!(!sum.is_empty() && sum.chars().count() <= 80, "{i}");
        assert!(i["modified"].is_i64() || i["modified"].is_u64() || i["info"] == true, "{i}");
        if let Some(s) = i.get("status") {
            assert!(s.as_str().unwrap().chars().count() <= 24);
            assert!(["ok", "warn", "info"].contains(&i["status_tone"].as_str().unwrap()));
        }
    }
    its
}

fn ids(its: &[serde_json::Value]) -> Vec<String> {
    its.iter().map(|i| i["id"].as_str().unwrap().to_string()).collect()
}

#[test]
fn offers_only_what_is_proven_gone() {
    let home = world("proven");
    let its = items(&home);
    let got = ids(&its);
    // The removed app: cache ticked, settings and data unticked. Penjing's own history names deno.
    let find = |id: &str| its.iter().find(|i| i["id"] == id).unwrap_or_else(|| panic!("{id} not offered: {got:?}"));
    let cache = find("app-leftover:cache/oldapp");
    assert_eq!(
        (cache["default"].as_bool(), cache["permanent"].as_bool(), cache["root"].as_bool()),
        (Some(true), Some(false), Some(false))
    );
    assert_eq!((cache["status"].as_str(), cache["status_tone"].as_str()), (Some("App removed"), Some("ok")));
    assert!(
        cache["summary"].as_str().unwrap().starts_with("Cache of oldapp, removed 100 days ago")
            || cache["summary"].as_str().unwrap().contains("removed 3 months ago"),
        "{cache}"
    );
    assert!(cache["bytes"].as_u64().is_some());
    for id in ["app-leftover:config/oldapp", "app-leftover:share/oldapp", "app-leftover:home/.deno"] {
        let it = find(id);
        assert_eq!(it["default"].as_bool(), Some(false), "{it}");
        assert_eq!(it["permanent"].as_bool(), Some(false));
        assert!(it["detail"].as_str().unwrap().contains("Trash"), "{it}");
    }
    assert!(find("app-leftover:config/oldapp")["detail"].as_str().unwrap().contains("dnf removed oldapp on "));
    assert!(find("app-leftover:home/.deno")["detail"].as_str().unwrap().contains("Penjing uninstalled system:deno"));
    // Kept: touched yesterday, installed package, same name installed without a removal, denylist, no proof (small),
    // a git repository, a link, an unrelated folder.
    for no in ["freshapp", "keepme", "keep-pkg", "gnome-thing", "dconf", "mystery", "gitapp", "linkapp", "other"] {
        assert!(!got.iter().any(|g| g.ends_with(&format!("/{no}"))), "{no} was offered: {got:?}");
    }
    assert!(!its.iter().any(|i| i["info"] == true), "a small unprovable folder must not make a row: {got:?}");
    assert_eq!(got.len(), 5, "{got:?}");
}

#[test]
fn an_unprovable_big_pile_is_one_info_row() {
    let home = world("info");
    sh(
        &home,
        "mkdir -p .cache/bigone && truncate -s 120M .cache/bigone/blob && find .cache/bigone -exec touch -h -d '200 days ago' {} +",
    );
    let its = items(&home);
    let info: Vec<_> = its.iter().filter(|i| i["info"] == true).collect();
    assert_eq!(info.len(), 1, "{its:#?}");
    assert!(info[0]["bytes"].as_u64().unwrap() >= 120 * 1024 * 1024);
    assert!(info[0]["detail"].as_str().unwrap().contains("bigone"), "{}", info[0]);
    assert!(info[0].get("default").is_none() || info[0]["default"] == false);
    assert!(!ids(&its).iter().any(|i| i.ends_with("/bigone")));
}

#[test]
fn a_folder_in_use_is_kept_and_a_list_that_cannot_be_read_offers_nothing() {
    let home = world("busy");
    let mut child =
        Command::new(home.join("busyapp-sleep")).arg("30").current_dir(home.join(".cache/busyapp")).spawn().unwrap();
    let got = ids(&items(&home));
    let _ = child.kill();
    let _ = child.wait();
    assert!(!got.iter().any(|g| g.ends_with("/busyapp")), "{got:?}");
    // rpm fails: nothing says what is installed, so nothing is offered.
    sh(&home, "printf '#!/bin/sh\\nexit 1\\n' > stubs/rpm");
    assert!(items(&home).is_empty());
}

#[test]
fn clean_moves_one_folder_to_the_trash_and_checks_the_rules_again() {
    let home = world("clean");
    let out = sh(
        &home,
        r#"PATH="$PLUGIN_PATH" "$PY" "$PLUGIN" clean app-leftover:cache/oldapp app-leftover:cache/keepme app-leftover:unknown 2>&1"#,
    );
    let last = out.lines().last().unwrap();
    let v: serde_json::Value = serde_json::from_str(last).unwrap_or_else(|_| panic!("{out}"));
    assert_eq!(v["cleaned"], serde_json::json!(["app-leftover:cache/oldapp"]), "{out}");
    let failed: Vec<_> = v["failed"].as_array().unwrap().iter().map(|f| f["id"].as_str().unwrap()).collect();
    assert_eq!(failed, ["app-leftover:cache/keepme", "app-leftover:unknown"], "{out}");
    assert!(!home.join(".cache/oldapp").exists());
    assert!(home.join(".local/share/Trash/files/oldapp/f").exists(), "not in the Trash");
    for kept in [".config/oldapp/settings", ".local/share/oldapp/db", ".cache/keepme/f", ".cache/freshapp/f", ".deno/f"]
    {
        assert!(home.join(kept).exists(), "{kept} was removed");
    }
    // The app is installed again: its folder is no longer offered, and a clean of it is refused.
    sh(&home, "echo oldapp >> stub-rpm");
    let out = sh(&home, r#"PATH="$PLUGIN_PATH" "$PY" "$PLUGIN" clean app-leftover:config/oldapp 2>/dev/null"#);
    assert!(out.contains("\"cleaned\": []"), "{out}");
    assert!(home.join(".config/oldapp/settings").exists());
}

#[test]
fn an_app_with_a_manifest_in_the_config_folder_is_known_not_a_leftover() {
    // The engine reads ~/.config/penjing/apps too (src/apps.rs search_path); a manifest there names an installed app.
    let home = world("cfg-manifest");
    sh(
        &home,
        "mkdir -p \"$HOME/.config/penjing/apps\" && printf 'id = \"oldapp\"\\n' > \"$HOME/.config/penjing/apps/oldapp.toml\"",
    );
    let names: Vec<String> = items(&home).iter().map(|i| i["name"].as_str().unwrap_or("").to_string()).collect();
    assert!(!names.iter().any(|n| n.contains("oldapp")), "an app with a manifest was offered: {names:?}");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn inside_a_container_nothing_is_offered_as_a_leftover() {
    // The home is shared with the host, but the packages and snaps are the container's: nothing is proven gone there.
    let home = temp_home("in-container");
    sh(&home, "mkdir -p .cache/someapp && echo x > .cache/someapp/f");
    let code = "import sys; sys.path.insert(0, sys.argv[1]); import app_leftovers as al\n\
al.IN_CONTAINER = True\nprint(len(al.candidates({})))";
    let o = Command::new("python3")
        .args(["-c", code, exe().parent().unwrap().to_str().unwrap()])
        .env("HOME", &home)
        .env("PENJING_IN_CONTAINER", "0")
        .env("PENJING_APPS_PATH", home.join("apps"))
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), "0");
    let _ = std::fs::remove_dir_all(&home);
}
