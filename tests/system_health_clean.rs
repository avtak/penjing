//! The health check's kernel-log reading and the system-clean plugin, on a throwaway home with fake programs: a
//! check that cannot read the journal says so, a preview that stays is reported, a package with no size is kept
//! in the list, and the Trash is never ticked by default. Nothing here touches the real Trash, packages or journal.

use std::os::unix::fs::PermissionsExt;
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

fn fake(bin: &Path, name: &str, text: &str) {
    std::fs::create_dir_all(bin).unwrap();
    std::fs::write(bin.join(name), text).unwrap();
    std::fs::set_permissions(bin.join(name), std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn is_root() -> bool {
    Command::new("id").arg("-u").output().map(|o| o.stdout == b"0\n").unwrap_or(false)
}

/// Calls the health check's kernel-log reading with a fake journalctl. Like a real one for an account outside the
/// journal group, it prints its hint on stderr, and `-q` hides that hint.
#[test]
fn the_kernel_log_check_says_when_the_account_cannot_read_the_journal() {
    let home = temp_home("health-journal");
    let bin = home.join("fakebin");
    fake(
        &bin,
        "journalctl",
        "#!/bin/sh\ncase \" $* \" in\n  *\" -q \"*) ;;\n  \
*) echo 'Hint: You are currently not seeing messages from other users and the system.' >&2 ;;\nesac\nexit 0\n",
    );
    let code = "import sys; sys.path.insert(0, sys.argv[1]); import health\nprint(health.fs_errors()['state'])";
    let o = Command::new("python3")
        .args(["-c", code, plugin("health", "").to_str().unwrap()])
        .env("HOME", &home)
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), "unknown", "a check that cannot read the journal said ok");
    let _ = std::fs::remove_dir_all(&home);
}

/// The system-clean script without its last lines (the dispatch), so that its functions can be called from bash.
fn library(home: &Path) -> PathBuf {
    let text = std::fs::read_to_string(plugin("system-clean", "system-clean.sh")).unwrap();
    let cut = text.find("\ncase \"${1:-}\" in").expect("the dispatch block");
    let lib = home.join("system-clean-lib.sh");
    std::fs::write(&lib, &text[..cut]).unwrap();
    lib
}

#[test]
fn an_apt_package_with_no_size_stays_in_the_unused_list() {
    let home = temp_home("apt-size");
    let bin = home.join("fakebin");
    fake(&bin, "apt-get", "#!/bin/sh\necho 'Remv metapkg [1.0]'\necho 'Remv sized [2.0]'\n");
    // A package with no Installed-Size field prints nothing.
    fake(&bin, "dpkg-query", "#!/bin/sh\n[ \"$4\" = sized ] && printf 2048 || true\n");
    let lib = library(&home);
    let o = Command::new("bash")
        .args(["-c", &format!("source '{}'; PM=apt; unneeded", lib.display())])
        .env("HOME", &home)
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&o.stdout).to_string();
    assert!(
        out.lines().any(|l| l == "metapkg 0"),
        "the package without a size is missing: {out}\n{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(out.lines().any(|l| l == "sized 2097152"), "{out}");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_preview_that_stays_is_reported_not_cleaned() {
    if is_root() {
        return; // root deletes in a read-only folder: nothing to test
    }
    let home = temp_home("thumbs");
    let thumbs = home.join(".cache/thumbnails/large");
    std::fs::create_dir_all(&thumbs).unwrap();
    std::fs::write(thumbs.join("p.png"), "x").unwrap();
    std::fs::set_permissions(&thumbs, std::fs::Permissions::from_mode(0o555)).unwrap();
    let o = Command::new("bash")
        .args([plugin("system-clean", "system-clean.sh").to_str().unwrap(), "clean", "thumbnails"])
        .env("HOME", &home)
        .env("PATH", "/usr/bin:/bin")
        .output()
        .unwrap();
    std::fs::set_permissions(&thumbs, std::fs::Permissions::from_mode(0o755)).unwrap();
    let v: serde_json::Value =
        serde_json::from_slice(&o.stdout).unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&o.stdout)));
    assert_eq!(v["cleaned"], serde_json::json!([]), "a preview that stayed was reported as cleaned: {v}");
    assert_eq!(v["failed"][0]["id"], "thumbnails", "{v}");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn the_trash_is_never_ticked_by_default() {
    // The Trash is emptied for good, so it is offered unticked, like the logs.
    let home = temp_home("trash-default");
    let bin = home.join("fakebin");
    fake(&bin, "gio", "#!/bin/sh\nexit 0\n");
    fake(&bin, "dnf5", "#!/bin/sh\nexit 0\n");
    let files = home.join(".local/share/Trash/files");
    std::fs::create_dir_all(&files).unwrap();
    std::fs::write(files.join("old.txt"), "x").unwrap();
    let o = Command::new("bash")
        .args([plugin("system-clean", "system-clean.sh").to_str().unwrap(), "clean", "--dry-run"])
        .env("HOME", &home)
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .output()
        .unwrap();
    let v: serde_json::Value =
        serde_json::from_slice(&o.stdout).unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&o.stdout)));
    let trash = v["items"].as_array().unwrap().iter().find(|i| i["id"] == "trash").unwrap_or_else(|| panic!("{v}"));
    assert_eq!((trash["permanent"].as_bool(), trash["default"].as_bool()), (Some(true), Some(false)), "{trash}");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn backup_check_reads_snapper_configs_it_cannot_list() {
    // openSUSE keeps /etc/snapper/configs for root only: the check must say so, not crash.
    if Command::new("id").arg("-u").output().map(|o| o.stdout == b"0\n").unwrap_or(true) {
        return;
    }
    let home = temp_home("backup-snapper");
    let code = "import os, sys; sys.path.insert(0, sys.argv[1]); import backup_check as b\n\
real_isdir, real_listdir = os.path.isdir, os.listdir\n\
os.path.isdir = lambda p: True if p == '/etc/snapper/configs' else real_isdir(p)\n\
def listdir(p='.'):\n    if p == '/etc/snapper/configs':\n        raise PermissionError(13, 'denied', p)\n    return real_listdir(p)\n\
os.listdir = listdir\n\
print(b.tools()['detail'])";
    let o = Command::new("python3")
        .args(["-c", code, plugin("backup-check", "").to_str().unwrap()])
        .env("HOME", &home)
        .env("PATH", "/usr/bin:/bin")
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let out = String::from_utf8_lossy(&o.stdout).to_string();
    assert!(out.contains("Snapper") && out.contains("need root"), "{out}");
    let _ = std::fs::remove_dir_all(&home);
}
