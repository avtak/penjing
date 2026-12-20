//! The root helper's jobs and polkit actions (helper/), and the system-clean plugin that calls them. Nothing here
//! runs as root or changes the system: the helper is only asked to print a rule or to refuse an item, and the
//! plugin only lists, against stand-in package tools.

use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn helper(args: &[&str]) -> (bool, String) {
    let o = Command::new("bash").arg(root().join("helper/penjing-root")).args(args).output().unwrap();
    (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}

/// The <action> element with this id, as text.
fn action(policy: &str, id: &str) -> Option<String> {
    let start = policy.find(&format!("<action id=\"{id}\">"))?;
    let end = start + policy[start..].find("</action>")?;
    Some(policy[start..end].to_string())
}

#[test]
fn what_cannot_be_undone_always_asks_for_the_password() {
    // Unused packages, old kernels, logs and crash dumps have their own action, which always asks and which the
    // "no password" rule never lists; the clean job, which that rule may cover, refuses them.
    let policy = std::fs::read_to_string(root().join("helper/org.penjing.policy")).unwrap();
    let a = action(&policy, "org.penjing.remove-old").expect("no org.penjing.remove-old action");
    assert!(a.contains(r#"key="org.freedesktop.policykit.exec.argv1">remove-old<"#), "{a}");
    for d in ["allow_any", "allow_inactive", "allow_active"] {
        assert!(a.contains(&format!("<{d}>auth_admin</{d}>")), "{d}: {a}");
    }
    let clean = action(&policy, "org.penjing.clean").unwrap();
    for word in ["kernel", "log", "crash", "unused"] {
        assert!(!clean.to_lowercase().contains(word), "the clean action still speaks of {word}: {clean}");
    }
    let (ok, rule) = helper(&["set-policy", "--print", "battery-limit=yes", "clean=yes"]);
    assert!(ok, "{rule}");
    assert!(rule.contains(r#"var free = ["org.penjing.battery-limit","org.penjing.clean"];"#), "{rule}");
    let (ok, out) = helper(&["set-policy", "--print", "remove-old=yes"]);
    assert!(!ok && out.contains("unknown job"), "{out}");
    // A job name is matched whole: two names with a space between are not one job.
    for bad in ["battery-limit clean=yes", "clean =yes", "lean=yes", "=yes"] {
        let (ok, out) = helper(&["set-policy", "--print", bad]);
        assert!(!ok && out.contains("unknown job"), "{bad}: {out}");
    }
    // Refused before anything runs: the names are checked first, and these are not the clean job's.
    for item in ["autoremove", "old-kernels", "journal", "coredumps"] {
        let (ok, out) = helper(&["clean", item]);
        assert!(!ok && out.contains("remove-old"), "{item}: {out}");
    }
    let (ok, out) = helper(&["remove-old", "pkg-cache", "trash"]);
    assert!(!ok && out.contains("unknown remove-old item 'trash'"), "{out}");
}

#[test]
fn a_cleanup_with_both_kinds_of_root_items_asks_once() {
    // remove-old always asks, so it may take the package cache along; clean, which "No password" may cover, never
    // takes anything of remove-old's (above). A helper from before that gets two calls, as it would refuse.
    let dir = std::env::temp_dir().join(format!("penjing-test-once-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let new = std::fs::read_to_string(root().join("helper/penjing-root")).unwrap();
    std::fs::write(dir.join("new"), &new).unwrap();
    std::fs::write(dir.join("old"), new.replace("coredumps|pkg-cache)", "coredumps)")).unwrap();
    let calls = |helper: &str, cache: &str, lasting: &str| {
        let script = format!(
            "eval \"$(sed -n '/^root_jobs()/,/^}}/p' \"$1\")\"; root_job() {{ echo \"$*\"; }}; HELPER_FILE=\"$2\"; cache=({cache}); lasting=({lasting}); root_jobs"
        );
        let o = Command::new("bash")
            .args(["-uc", &script, "x"])
            .arg(root().join("plugins/system-clean/system-clean.sh"))
            .arg(dir.join(helper))
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8_lossy(&o.stdout).lines().map(String::from).collect::<Vec<_>>()
    };
    assert_eq!(calls("new", "pkg-cache", "old-kernels journal"), ["remove-old pkg-cache old-kernels journal"]);
    assert_eq!(calls("old", "pkg-cache", "old-kernels"), ["clean pkg-cache", "remove-old old-kernels"]);
    assert_eq!(
        calls("new", "pkg-cache", ""),
        ["clean pkg-cache"],
        "the cache alone stays with the job the setting may cover"
    );
    assert_eq!(calls("new", "", "journal"), ["remove-old journal"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A folder of links to every program on PATH except the package managers, so a test can choose which one exists.
fn path_without_package_managers(dir: &Path) -> PathBuf {
    let sys = dir.join("sysbin");
    std::fs::create_dir_all(&sys).unwrap();
    let skip =
        ["dnf", "dnf4", "dnf5", "dnf-3", "yum", "apt-get", "apt", "zypper", "pacman", "rpm", "dpkg-query", "pkcon"];
    for d in std::env::var("PATH").unwrap_or_default().split(':').filter(|d| !d.is_empty()) {
        let Ok(rd) = std::fs::read_dir(d) else { continue };
        for e in rd.flatten() {
            let n = e.file_name();
            if skip.iter().any(|s| n == *s) || sys.join(&n).symlink_metadata().is_ok() {
                continue;
            }
            let _ = std::os::unix::fs::symlink(e.path(), sys.join(&n));
        }
    }
    sys
}

fn system_clean_items(home: &Path, fakes: &[(&str, &str)]) -> Vec<String> {
    use std::os::unix::fs::PermissionsExt;
    let bin = home.join("fakebin");
    let _ = std::fs::remove_dir_all(&bin);
    std::fs::create_dir_all(&bin).unwrap();
    for (name, text) in fakes {
        std::fs::write(bin.join(name), text).unwrap();
        std::fs::set_permissions(bin.join(name), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let sys = path_without_package_managers(home);
    let o = Command::new(root().join("plugins/system-clean/system-clean.sh"))
        .args(["clean", "--dry-run"])
        .env("HOME", home)
        .env("PATH", format!("{}:{}", bin.display(), sys.display()))
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    v["items"].as_array().unwrap().iter().map(|i| i["id"].as_str().unwrap().to_string()).collect()
}

#[test]
fn old_kernels_are_offered_only_with_dnf5() {
    // dnf 4's remove --oldinstallonly has no --limit: the helper could not keep the newest two, so it is not offered.
    let home = std::env::temp_dir().join(format!("penjing-test-kernels-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).unwrap();
    let rpm = "#!/bin/sh\ncase \"$*\" in\n  *kernel-core*) printf '6.1.1-1.fc40.x86_64\\n6.2.1-1.fc40.x86_64\\n6.3.1-1.fc40.x86_64\\n6.4.1-1.fc40.x86_64\\n' ;;\n  *) printf '6.1.1-1.fc40.x86_64 1000\\n' ;;\nesac\n";
    let dnf = "#!/bin/sh\nexit 0\n";
    let with4 = system_clean_items(&home, &[("rpm", rpm), ("dnf", dnf)]);
    assert!(!with4.iter().any(|i| i == "old-kernels"), "offered with dnf 4: {with4:?}");
    let with5 = system_clean_items(&home, &[("rpm", rpm), ("dnf5", dnf)]);
    assert!(with5.iter().any(|i| i == "old-kernels"), "not offered with dnf5: {with5:?}");
    let _ = std::fs::remove_dir_all(&home);
}

/// system-clean's dry run (or a clean) with a stand-in journalctl and the helper file it reads set to `helper`.
fn system_clean_with_helper(home: &Path, helper: &str, args: &[&str]) -> serde_json::Value {
    use std::os::unix::fs::PermissionsExt;
    let bin = home.join("fakebin");
    std::fs::create_dir_all(&bin).unwrap();
    let j = bin.join("journalctl");
    std::fs::write(&j, "#!/bin/sh\necho 'Archived and active journals take up 1.2G in the file system.'\n").unwrap();
    std::fs::set_permissions(&j, std::fs::Permissions::from_mode(0o755)).unwrap();
    let h = home.join("penjing-root");
    std::fs::write(&h, helper).unwrap();
    std::fs::set_permissions(&h, std::fs::Permissions::from_mode(0o755)).unwrap();
    let o = Command::new(root().join("plugins/system-clean/system-clean.sh"))
        .args(args)
        .env("HOME", home)
        .env("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap()))
        .env("PENJING_HELPER_FILE", &h)
        .output()
        .unwrap();
    serde_json::from_slice(&o.stdout).unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&o.stderr)))
}

#[test]
fn an_older_helper_is_named_on_every_item_that_needs_remove_old() {
    // An older helper has no remove-old job: with "No password" it would remove packages and logs without asking.
    // The rows say to install it again (detail and status), and a clean refuses them before any root step.
    let home = std::env::temp_dir().join(format!("penjing-test-oldhelper-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).unwrap();
    let old = "#!/bin/bash\ncase \"${1:-}\" in\n  battery-limit) ;;\n  clean)         shift; clean \"$@\" ;;\nesac\n";
    let v = system_clean_with_helper(&home, old, &["clean", "--dry-run"]);
    let journal = v["items"].as_array().unwrap().iter().find(|i| i["id"] == "journal").unwrap_or_else(|| panic!("{v}"));
    assert_eq!(journal["status"], "Update the helper", "{journal}");
    assert_eq!(journal["status_tone"], "warn", "{journal}");
    assert!(journal["detail"].as_str().unwrap().contains("Install it again before this can be cleaned"), "{journal}");
    let v = system_clean_with_helper(&home, old, &["clean", "journal"]);
    assert_eq!(v["cleaned"].as_array().unwrap().len(), 0, "{v}");
    assert!(v["failed"][0]["error"].as_str().unwrap().contains("from an older Penjing"), "{v}");
    // The current helper: no such words on the row. (Only listed: a clean here could reach pkexec.)
    let new = std::fs::read_to_string(root().join("helper/penjing-root")).unwrap();
    let v = system_clean_with_helper(&home, &new, &["clean", "--dry-run"]);
    let journal = v["items"].as_array().unwrap().iter().find(|i| i["id"] == "journal").unwrap();
    assert!(
        journal.get("status").is_none() && !journal["detail"].as_str().unwrap().contains("older Penjing"),
        "{journal}"
    );
    let _ = std::fs::remove_dir_all(&home);
}
