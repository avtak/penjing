//! plugins/system/pkcon_remove.py answers PackageKit's "Proceed with changes? [N/y]" only when PackageKit's own
//! plan holds nothing beyond what penjing planned. Run against a stand-in `pkcon` that prints a plan and records
//! the answer it got.

use std::path::{Path, PathBuf};
use std::process::Command;

fn fake_pkcon(dir: &Path, listed: &[&str]) -> PathBuf {
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let mut script = String::from("#!/bin/sh\ncase \"$2\" in resolve) echo \"Installed    foo-1.0-1.fc45.x86_64 (installed:fedora)\"; exit 0;; esac\necho \"The following packages have to be removed:\"\n");
    for l in listed {
        script.push_str(&format!("echo \"  {l}\"\n"));
    }
    script.push_str(&format!("echo \"$*\" > '{}'\n", dir.join("args").display()));
    script.push_str(&format!("printf 'Proceed with changes? [N/y] '\nread a\necho \"$a\" > '{}'\necho \"Removing\"\n", dir.join("answer").display()));
    std::fs::write(bin.join("pkcon"), script).unwrap();
    Command::new("chmod").arg("+x").arg(bin.join("pkcon")).status().unwrap();
    bin
}

fn run(tag: &str, listed: &[&str], allow: &str) -> (i32, String, String) {
    let (code, answer, out, _) = run_with(tag, listed, allow, &["foo"]);
    (code, answer, out)
}

/// Also the arguments the stand-in pkcon was started with (after `-p`).
fn run_with(tag: &str, listed: &[&str], allow: &str, pkgs: &[&str]) -> (i32, String, String, String) {
    let dir = std::env::temp_dir().join(format!("penjing-pkcon-remove-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bin = fake_pkcon(&dir, listed);
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/system/pkcon_remove.py");
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default());
    let o = Command::new("python3").arg("-I").arg(script).args(["--allow", allow, "--"]).args(pkgs).env("PATH", path).output().unwrap();
    let answer = std::fs::read_to_string(dir.join("answer")).unwrap_or_default().trim().to_string();
    let args = std::fs::read_to_string(dir.join("args")).unwrap_or_default().trim().to_string();
    let _ = std::fs::remove_dir_all(&dir);
    (o.status.code().unwrap_or(-1), answer, String::from_utf8_lossy(&o.stdout).into_owned(), args)
}

#[test]
fn a_plan_inside_what_penjing_planned_is_accepted() {
    // rpm-style and deb-style names, the app and its unused dependency.
    let (code, answer, _) = run("ok", &["foo-1.2-3.fc45.x86_64", "libfoo-common-1.2-3.fc45.noarch"], "foo,libfoo-common");
    assert_eq!((code, answer.as_str()), (0, "y"));
    let (code, answer, _) = run("deb", &["foo-1.2-3.amd64"], "foo");
    assert_eq!((code, answer.as_str()), (0, "y"));
    // PackageKit's own spelling, with a description after it.
    let (code, answer, _) = run("pk", &["foo_1.2-3.fc45_x86_64  Interactive thing", "libfoo-common_1.2-3.fc45_noarch  Shared"], "foo,libfoo-common");
    assert_eq!((code, answer.as_str()), (0, "y"));
}

#[test]
fn a_plan_with_anything_more_is_refused() {
    let (code, answer, out) = run("more", &["foo-1.2-3.fc45.x86_64", "gnome-shell-49.1-1.fc45.x86_64"], "foo");
    assert_eq!((code, answer.as_str()), (3, "n"), "{out}");
    assert!(out.contains("gnome-shell") && out.contains("Nothing was removed"), "{out}");
}

#[test]
fn names_that_only_start_alike_are_not_the_package() {
    // "foo-bar" is another package, not foo's version.
    let (code, answer, _) = run("alike", &["foo-bar-1.0-1.fc45.x86_64"], "foo");
    assert_eq!((code, answer.as_str()), (3, "n"));
    let (code, answer, _) = run("alike2", &["foobar_1.0-1.fc45_x86_64  Other"], "foo");
    assert_eq!((code, answer.as_str()), (3, "n"));
}

#[test]
fn only_the_planned_names_are_removed_and_never_with_autoremove() {
    // apt's --auto-remove is global: it would take the orphans of today along. The names are passed one by one.
    let (code, answer, _, args) = run_with("exact", &["foo-1.2-3.amd64", "libfoo1-1.2-3.amd64"], "foo,libfoo1", &["foo", "libfoo1"]);
    assert_eq!((code, answer.as_str()), (0, "y"));
    assert_eq!(args, "-p remove -- foo libfoo1");
    assert!(!args.contains("autoremove"));
}
