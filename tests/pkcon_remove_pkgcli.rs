//! plugins/system/pkcon_remove.py on pkgcli (PackageKit 1.4, Arch and Ubuntu 26.04): the package is gone only when every
//! record on the system agrees (rpm and dpkg can both be here), a package choice is never waited for, and the escape
//! sequences a terminal sends are not part of the plan (review 20.12.2026). Stand-in tools; nothing is removed.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

/// A throwaway PATH with pkgcli, rpm and (optionally) dpkg-query; `rpm -q` says foo is not installed unless
/// `installed` exists in the folder, `dpkg-query -W -f=${Status}` says what `dpkg` says.
fn lab(tag: &str, pkgcli: &str, dpkg_says_installed: bool) -> PathBuf {
    let d = std::env::temp_dir().join(format!("penjing-pkcon-pkgcli-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("bin")).unwrap();
    for t in ["bash", "sh", "env", "python3", "cat", "grep", "sed", "awk", "sleep", "rm", "touch", "dirname"] {
        if let Some(p) = std::env::var("PATH").unwrap().split(':').map(|d| Path::new(d).join(t)).find(|p| p.is_file()) {
            std::os::unix::fs::symlink(p, d.join("bin").join(t)).unwrap();
        }
    }
    let l = d.display().to_string();
    stub(
        &d,
        "rpm",
        &format!(
            "case \"$1\" in\n  -qa) echo foo ;;\n  -q) if [ -e {l}/installed ] && [ \"$3\" = foo ]; then exit 0; fi; echo 'package foo is not installed'; exit 1 ;;\nesac"
        ),
    );
    if dpkg_says_installed {
        stub(&d, "dpkg-query", "case \"$*\" in *Status*) echo 'install ok installed' ;; *) echo foo ;; esac");
    }
    stub(
        &d,
        "pkgcli",
        &format!(
            "L={l}\necho \"$*\" >> $L/calls\nask() {{ printf '%s [N/y] ' \"$1\" > /dev/tty; read -r a < /dev/tty; echo \"$a\" >> $L/answers; }}\n\
         case \"$*\" in *resolve*) echo '{{\"name\":\"foo\",\"state\":\"installed\"}}'; exit 0;; esac\n{pkgcli}"
        ),
    );
    d
}

fn stub(lab: &Path, name: &str, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    let f = lab.join("bin").join(name);
    std::fs::write(&f, format!("#!/bin/bash\n{body}\n")).unwrap();
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn read(lab: &Path, f: &str) -> String {
    std::fs::read_to_string(lab.join(f)).unwrap_or_default()
}

/// pkcon_remove.py for foo, with the given environment limits; (exit code, stdout).
fn remove(lab: &Path) -> (i32, String, Instant) {
    let start = Instant::now();
    let o = Command::new("python3")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/system/pkcon_remove.py"))
        .args(["--allow", "foo", "--", "foo"])
        .env("PATH", lab.join("bin"))
        .env("PENJING_PKCON_QUIET", "1")
        .env("PENJING_PKCON_HANG", "6")
        .output()
        .unwrap();
    (o.status.code().unwrap_or(-1), String::from_utf8_lossy(&o.stdout).into_owned(), start)
}

const PLAN: &str =
    "echo 'The following packages have to be removed:'; echo ' foo-1.0-1.amd64 the app'; ask 'Proceed with changes?'";

#[test]
fn a_package_that_dpkg_still_lists_is_not_taken_as_removed() {
    // rpm does not know foo, dpkg does (Debian with rpm installed). The removal then never finishes: it is stopped
    // only once no record says foo is there.
    let d = lab("dpkg", &format!("case \"$*\" in *remove*) {PLAN}; [ \"$a\" = y ] && exec sleep 60 ;; esac"), true);
    let (code, out, _) = remove(&d);
    assert_ne!(code, 0, "{out}");
    assert!(out.contains("gave no sign of life") && !out.contains("PackageKit removed it"), "{out}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_stuck_removal_is_stopped_once_no_record_has_the_package() {
    // Neither rpm nor dpkg knows foo (the removal is done): pkcon is stopped and that is success.
    let d = lab("gone", &format!("case \"$*\" in *remove*) {PLAN}; [ \"$a\" = y ] && exec sleep 60 ;; esac"), false);
    let (code, out, _) = remove(&d);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("PackageKit removed it"), "{out}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_package_choice_is_declined_and_not_waited_for() {
    // pkgcli asks which package a name means: 0 ends it, at once, rather than waiting for ever.
    let body = "case \"$*\" in *remove*) printf 'Please choose the correct package: ' > /dev/tty; read -r a < /dev/tty; \
        echo \"choice $a\" >> $L/answers; echo 'Error: User aborted selection' >&2; exit 4 ;; esac";
    let d = lab("choose", body, false);
    let (code, out, start) = remove(&d);
    assert_ne!(code, 0, "{out}");
    assert_eq!(read(&d, "answers"), "choice 0\n", "{out}");
    assert!(out.contains("more than one package"), "{out}");
    assert!(start.elapsed().as_secs() < 5, "waited for the choice");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_terminal_escape_with_a_question_mark_is_not_part_of_the_plan() {
    // \x1b[?25l (cursor hidden) in front of a package line: the line is still the plan's package.
    let d = lab(
        "esc",
        "case \"$*\" in *remove*) echo 'The following packages have to be removed:'; \
        printf '\\033[?25l foo-1.0-1.amd64 the app\\n'; ask 'Proceed with changes?'; echo Removed ;; esac",
        false,
    );
    let (code, out, _) = remove(&d);
    assert_eq!(code, 0, "{out}");
    assert_eq!(read(&d, "answers"), "y\n", "{out}");
    let _ = std::fs::remove_dir_all(&d);
}
