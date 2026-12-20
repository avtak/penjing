//! The menu-entries cleanup plugin on a throwaway home: broken, hidden-by-choice, duplicate and dead-link cases, and
//! that `clean` trashes only what was offered. Nothing here touches the real home.

use std::path::{Path, PathBuf};
use std::process::Command;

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
        .env("PENJING_IN_CONTAINER", "0")
        .env("PENJING_MENU_SYSTEM_DIRS", home.join("sysapps"))
        .env("PATH", "/usr/bin:/bin")
        .env_remove("XDG_DATA_HOME")
        .env_remove("XDG_CACHE_HOME")
        .env_remove("XDG_CONFIG_HOME")
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&o.stdout).to_string();
    assert!(o.status.success(), "script failed:\n{out}\n{}", String::from_utf8_lossy(&o.stderr));
    out
}

fn exe() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/menu-entries/menu_entries.py")
}

fn items(home: &Path) -> Vec<serde_json::Value> {
    let out = sh(home, &format!("python3 {} clean --dry-run", exe().display()));
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    let its = v["items"].as_array().unwrap().clone();
    for i in &its {
        assert!(i["summary"].as_str().is_some_and(|s| !s.is_empty() && s.chars().count() <= 80), "{i}");
        assert!(i["status"].as_str().is_some_and(|s| s.chars().count() <= 24), "{i}");
        assert!(i["modified"].is_i64() || i["modified"].is_u64(), "{i}");
        assert_eq!(i["root"], false);
        assert_eq!(i["permanent"], false);
    }
    its
}

fn ids(its: &[serde_json::Value]) -> Vec<String> {
    its.iter().map(|i| i["id"].as_str().unwrap().to_string()).collect()
}

#[test]
fn offers_broken_and_duplicate_entries_and_cleans_only_what_was_asked() {
    if Command::new("gio").arg("--version").output().is_err() {
        return; // nothing is offered without a Trash to move it to
    }
    let home = temp_home("menu");
    sh(
        &home,
        r#"
        A=~/.local/share/applications; mkdir -p $A ~/sysapps ~/.local/bin ~/.config/autostart ~/tools
        de() { printf '[Desktop Entry]\nType=Application\nName=%s\n%s\n' "$2" "$3" > "$1"; }
        printf '#!/bin/sh\n' > ~/tools/prog; chmod +x ~/tools/prog
        printf '#!/bin/sh\n' > ~/tools/same; chmod +x ~/tools/same
        de ~/sysapps/ai.opencode.desktop OpenCode 'Exec=/tools-system/opencode'
        de ~/sysapps/sysdup.desktop SysDup "Exec=$HOME/tools/same"
        de $A/gone.desktop Gone "Exec=$HOME/removed-app/gone-prog %U"
        de $A/ai.opencode.desktop OpenCode $'Exec=/usr/bin/ai.opencode.nope\nNoDisplay=true'
        de $A/hidden-ok.desktop HiddenOk $'Exec='$HOME$'/tools/prog\nNoDisplay=true'
        de $A/envprog.desktop EnvProg "Exec=env A=1 $HOME/tools/prog"
        de $A/shell.desktop Shell "Exec=sh -c /nonexistent/x"
        de $A/trymiss.desktop TryMiss $'Exec='$HOME$'/tools/prog\nTryExec=/nonexistent/try'
        de $A/penjing-same.desktop Same "Exec=$HOME/tools/same"
        de ~/.config/autostart/auto-gone.desktop AutoGone 'Exec=nonexistent-cmd-xyz'
        ln -s /nonexistent/target ~/.local/bin/deadlink
        ln -s ~/tools/prog ~/.local/bin/goodlink
    "#,
    );
    let its = items(&home);
    let got = ids(&its);
    let want = [
        "menu-entry:apps/ai.opencode.desktop",
        "menu-entry:apps/gone.desktop",
        "menu-entry:apps/penjing-same.desktop",
        "menu-entry:apps/trymiss.desktop",
        "menu-entry:autostart/auto-gone.desktop",
        "menu-link:deadlink",
    ];
    assert_eq!(got, want, "{its:?}");
    let by = |id: &str| its.iter().find(|i| i["id"] == id).unwrap();
    assert!(
        by("menu-entry:apps/ai.opencode.desktop")["detail"]
            .as_str()
            .unwrap()
            .contains("It hides the system's OpenCode entry")
    );
    assert_eq!(by("menu-entry:apps/gone.desktop")["default"], true);
    assert_eq!(by("menu-entry:apps/gone.desktop")["status"], "Program missing");
    assert_eq!(by("menu-entry:apps/penjing-same.desktop")["default"], false);
    assert_eq!(by("menu-entry:apps/penjing-same.desktop")["status_tone"], "warn");
    assert!(by("menu-entry:apps/penjing-same.desktop")["detail"].as_str().unwrap().contains("SysDup"));

    // clean one broken entry and the duplicate; an id that no longer qualifies is refused.
    let out = sh(
        &home,
        &format!(
            "python3 {} clean menu-entry:apps/gone.desktop menu-entry:apps/penjing-same.desktop menu-entry:apps/envprog.desktop",
            exe().display()
        ),
    );
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(
        v["cleaned"],
        serde_json::json!(["menu-entry:apps/gone.desktop", "menu-entry:apps/penjing-same.desktop"]),
        "{v}"
    );
    assert_eq!(v["failed"][0]["id"], "menu-entry:apps/envprog.desktop", "{v}");
    let a = home.join(".local/share/applications");
    assert!(!a.join("gone.desktop").exists() && !a.join("penjing-same.desktop").exists());
    for stays in ["ai.opencode.desktop", "hidden-ok.desktop", "envprog.desktop", "shell.desktop", "trymiss.desktop"] {
        assert!(a.join(stays).exists(), "{stays} must stay");
    }
    assert!(home.join(".local/bin/deadlink").symlink_metadata().is_ok());
    let trash = home.join(".local/share/Trash/files");
    assert!(trash.join("gone.desktop").exists() && trash.join("penjing-same.desktop").exists(), "not in the Trash");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_broken_entry_is_ticked_only_on_strong_proof() {
    if Command::new("gio").arg("--version").output().is_err() {
        return;
    }
    let home = temp_home("menu-proof");
    sh(
        &home,
        r#"
        A=~/.local/share/applications; mkdir -p $A ~/sysapps ~/nas ~/old
        de() { printf '[Desktop Entry]\nType=Application\nName=%s\n%s\n' "$2" "$3" > "$1"; }
        touch ~/old/other
        de $A/home-gone.desktop HomeGone "Exec=$HOME/old/gone-prog"
        de $A/usr-gone.desktop UsrGone 'Exec=/usr/bin/penjing-test-no-such-program'
        de $A/bare.desktop Bare 'Exec=penjing-test-no-such-command --x'
        de $A/elsewhere.desktop Elsewhere 'Exec=/media/disk/app/run'
        de $A/unmounted.desktop Unmounted "Exec=$HOME/nas/apps/tool"
        de $A/try-bare.desktop TryBare $'Exec=/usr/bin/env\nTryExec=penjing-test-no-such-command'
    "#,
    );
    let its = items(&home);
    let by = |id: &str| {
        its.iter()
            .find(|i| i["id"] == format!("menu-entry:apps/{id}.desktop"))
            .unwrap_or_else(|| panic!("{id} not offered: {its:?}"))
    };
    // A program gone from the system's folders or from a home folder that is there: ticked.
    for id in ["home-gone", "usr-gone"] {
        assert_eq!(by(id)["default"], true, "{}", by(id));
    }
    // Offered, but not ticked: a command the session's PATH may find, a program elsewhere, a folder like an empty mount point.
    for id in ["bare", "elsewhere", "unmounted", "try-bare"] {
        assert_eq!(by(id)["default"], false, "{}", by(id));
        assert!(by(id)["detail"].as_str().unwrap().contains("Not ticked: "), "{}", by(id));
    }
    let _ = std::fs::remove_dir_all(&home);
}

/// The dry run with a fake `flatpak` first on PATH: `flatpak info ID` succeeds only for org.kept.App.
fn items_with_fake_flatpak(home: &Path) -> Vec<serde_json::Value> {
    use std::os::unix::fs::PermissionsExt;
    let bin = home.join("fakebin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("flatpak"), "#!/bin/sh\n[ \"$2\" = org.kept.App ] || exit 1\nexit 0\n").unwrap();
    std::fs::set_permissions(bin.join("flatpak"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let o = Command::new("python3")
        .args([exe().to_str().unwrap(), "clean", "--dry-run"])
        .env("HOME", home)
        .env("PENJING_IN_CONTAINER", "0")
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .env("PENJING_MENU_SYSTEM_DIRS", home.join("sysapps"))
        .env_remove("XDG_DATA_HOME")
        .env_remove("XDG_CONFIG_HOME")
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    v["items"].as_array().unwrap().clone()
}

#[test]
fn a_flatpak_launcher_with_an_option_is_judged_by_its_app_id() {
    // `flatpak run --branch stable ID`: the ID is the word after the option, not the value of --branch.
    let home = temp_home("menu-flatpak");
    sh(
        &home,
        r#"
        A=~/.local/share/applications; mkdir -p $A ~/sysapps
        printf '[Desktop Entry]\nType=Application\nName=Kept\nExec=%s/fakebin/flatpak run --branch stable org.kept.App\n' "$HOME" > $A/kept.desktop
        printf '[Desktop Entry]\nType=Application\nName=Gone\nExec=%s/fakebin/flatpak run org.gone.App\n' "$HOME" > $A/gone.desktop
    "#,
    );
    let its = items_with_fake_flatpak(&home);
    let names = ids(&its);
    assert!(!names.iter().any(|n| n.contains("kept.desktop")), "a working launcher was offered: {names:?}");
    assert!(names.iter().any(|n| n.contains("gone.desktop")), "{names:?}");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_launcher_with_a_backslash_outside_quotes_is_not_judged() {
    // Desktop Entry escapes are not read here: `/opt/My\ App/run` would be taken as the program `/opt/My\`.
    let code = "import sys; sys.path.insert(0, sys.argv[1]); import menu_entries as m\n\
print(m.judge({'Type': 'Application', 'Exec': '/opt/My\\\\ App/run'}))";
    let o = Command::new("python3")
        .args(["-c", code, exe().parent().unwrap().to_str().unwrap()])
        .env("PATH", "/usr/bin:/bin")
        .env("PENJING_IN_CONTAINER", "0")
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(
        String::from_utf8_lossy(&o.stdout).trim().starts_with("('unknown'"),
        "{}",
        String::from_utf8_lossy(&o.stdout)
    );
}

#[test]
fn inside_a_container_no_host_program_or_flatpak_app_is_proven_gone() {
    // Toolbox and Distrobox share the home folder, not the programs: a host app is not missing from the container.
    let code = "import sys; sys.path.insert(0, sys.argv[1]); import menu_entries as m\n\
m.IN_CONTAINER = True\n\
print(m.flatpak_state('org.kept.App'), m.doubt('/usr/nothere/program') is not None)";
    let o = Command::new("python3")
        .args(["-c", code, exe().parent().unwrap().to_str().unwrap()])
        .env("PATH", "/usr/bin:/bin")
        .env("PENJING_IN_CONTAINER", "0")
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), "unknown True");
}
