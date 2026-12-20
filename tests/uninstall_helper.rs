//! plugins/system/pkcon_remove.py answers PackageKit's "Proceed with changes? [N/y]" only when PackageKit's own
//! plan holds nothing beyond what penjing planned. Run against a stand-in `pkcon` that prints a plan and records
//! the answer it got.

use std::path::{Path, PathBuf};
use std::process::Command;

const HEADER: &str = "The following packages have to be removed:";

fn fake_pkcon(dir: &Path, header: &str, listed: &[&str]) -> PathBuf {
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let mut script = String::from(
        "#!/bin/sh\ncase \"$2\" in resolve) echo \"Installed    foo-1.0-1.fc45.x86_64 (installed:fedora)\"; exit 0;; esac\n",
    );
    if !header.is_empty() {
        script.push_str(&format!("echo \"{header}\"\n"));
    }
    for l in listed {
        script.push_str(&format!("echo \"  {l}\"\n"));
    }
    script.push_str(&format!("echo \"$*\" > '{}'\n", dir.join("args").display()));
    script.push_str(&format!(
        "printf 'Proceed with changes? [N/y] '\nread a\necho \"$a\" > '{}'\necho \"Removing\"\n",
        dir.join("answer").display()
    ));
    std::fs::write(bin.join("pkcon"), script).unwrap();
    Command::new("chmod").arg("+x").arg(bin.join("pkcon")).status().unwrap();
    // The system's own records (a stand-in rpm, first on PATH): every package these tests print is installed.
    let mut names: Vec<String> = INSTALLED.iter().map(std::string::ToString::to_string).collect();
    names.extend((0..400).map(|i| format!("package-number-{i}")));
    std::fs::write(bin.join("installed"), names.join("\n") + "\n").unwrap();
    let rpm = format!(
        "#!/bin/sh\ncase \"$1\" in -qa) cat '{0}';; -q) grep -qx -- \"$3\" '{0}';; esac\n",
        bin.join("installed").display()
    );
    std::fs::write(bin.join("rpm"), rpm).unwrap();
    Command::new("chmod").arg("+x").arg(bin.join("rpm")).status().unwrap();
    bin
}

const INSTALLED: &[&str] = &[
    "foo",
    "libfoo-common",
    "libfoo1",
    "bar",
    "gnome-shell",
    "foo-bar",
    "foobar",
    "python3",
    "python3-requests",
    "gcc",
    "gcc-13",
    "hello",
    "systemd",
    "foo-2",
];

fn run(tag: &str, listed: &[&str], allow: &str) -> (i32, String, String) {
    let (code, answer, out, _) = run_with(tag, HEADER, listed, allow, &["foo"]);
    (code, answer, out)
}

/// Also the arguments the stand-in pkcon was started with (after `-p`).
fn run_with(tag: &str, header: &str, listed: &[&str], allow: &str, pkgs: &[&str]) -> (i32, String, String, String) {
    let dir = std::env::temp_dir().join(format!("penjing-pkcon-remove-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bin = fake_pkcon(&dir, header, listed);
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/system/pkcon_remove.py");
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default());
    let o = Command::new("python3")
        .arg("-I")
        .arg(script)
        .args(["--allow", allow, "--"])
        .args(pkgs)
        .env("PATH", path)
        .output()
        .unwrap();
    let answer = std::fs::read_to_string(dir.join("answer")).unwrap_or_default().trim().to_string();
    let args = std::fs::read_to_string(dir.join("args")).unwrap_or_default().trim().to_string();
    let _ = std::fs::remove_dir_all(&dir);
    (o.status.code().unwrap_or(-1), answer, String::from_utf8_lossy(&o.stdout).into_owned(), args)
}

#[test]
fn a_plan_inside_what_penjing_planned_is_accepted() {
    // rpm-style and deb-style names, the app and its unused dependency.
    let (code, answer, _) =
        run("ok", &["foo-1.2-3.fc45.x86_64", "libfoo-common-1.2-3.fc45.noarch"], "foo,libfoo-common");
    assert_eq!((code, answer.as_str()), (0, "y"));
    let (code, answer, _) = run("deb", &["foo-1.2-3.amd64"], "foo");
    assert_eq!((code, answer.as_str()), (0, "y"));
    // PackageKit's own spelling, with a description after it.
    let (code, answer, _) = run(
        "pk",
        &["foo_1.2-3.fc45_x86_64  Interactive thing", "libfoo-common_1.2-3.fc45_noarch  Shared"],
        "foo,libfoo-common",
    );
    assert_eq!((code, answer.as_str()), (0, "y"));
    // openSUSE's: name_version.arch (seen in the VM, 19.11.2026).
    let (code, answer, _) =
        run("suse", &["foo_1.4.7+git20260501.6e39144-1.2.x86_64  Usage and stats for processes"], "foo");
    assert_eq!((code, answer.as_str()), (0, "y"));
    let (code, answer, _) =
        run("suse-more", &["foo_1.4.7+git20260501.6e39144-1.2.x86_64  A", "bar_2.0-1.1.noarch  B"], "foo");
    assert_eq!((code, answer.as_str()), (3, "n"));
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
    let (code, answer, _, args) =
        run_with("exact", HEADER, &["foo-1.2-3.amd64", "libfoo1-1.2-3.amd64"], "foo,libfoo1", &["foo", "libfoo1"]);
    assert_eq!((code, answer.as_str()), (0, "y"));
    assert_eq!(args, "-p remove -- foo libfoo1");
    assert!(!args.contains("autoremove"));
}

/// A long plan: pkcon lists hundreds of packages, one per line.
fn long_plan(n: usize) -> Vec<String> {
    (0..n).map(|i| format!("package-number-{i}-1.2-3.fc45.x86_64")).collect()
}

#[test]
fn a_long_plan_is_read_whole() {
    // 400 packages, none allowed: the plan is far past 8000 bytes, and the header is at its very beginning.
    // Once only the last 8000 bytes were kept, the header was gone and the plan passed unchecked.
    let plan = long_plan(400);
    let listed: Vec<&str> = plan.iter().map(String::as_str).collect();
    let (code, answer, out) = run("long-bad", &listed, "foo");
    assert_eq!((code, answer.as_str()), (3, "n"), "{}", &out[..out.len().min(400)]);
    assert!(out.contains("Nothing was removed"));
    // One stranger at the very end of a long plan of allowed packages is still found.
    let mut ok: Vec<String> = long_plan(400);
    ok.push("gnome-shell-49.1-1.fc45.x86_64".into());
    let allow =
        (0..400).map(|i| format!("package-number-{i}")).chain(["foo".to_string()]).collect::<Vec<_>>().join(",");
    let listed: Vec<&str> = ok.iter().map(String::as_str).collect();
    let (code, answer, out) = run("long-last", &listed, &allow);
    assert_eq!((code, answer.as_str()), (3, "n"), "{}", &out[out.len().saturating_sub(300)..]);
    // The same plan without the stranger is accepted: being long is not a reason to refuse.
    let listed: Vec<&str> = ok[..400].iter().map(String::as_str).collect();
    let (code, answer, _) = run("long-ok", &listed, &allow);
    assert_eq!((code, answer.as_str()), (0, "y"));
}

#[test]
fn a_plan_whose_header_was_not_read_is_refused() {
    // No "have to be removed" at all: nothing says what goes, so the answer is no.
    let (code, answer, _, _) = run_with("noheader", "", &["foo-1.2-3.amd64"], "foo", &["foo"]);
    assert_eq!((code, answer.as_str()), (3, "n"));
    // Another kind of change in a removal is refused too.
    let (code, answer, _, _) =
        run_with("installs", "The following packages have to be installed:", &["foo-1.2-3.amd64"], "foo", &["foo"]);
    assert_eq!((code, answer.as_str()), (3, "n"));
}

#[test]
fn a_name_is_what_comes_before_a_version_that_starts_with_a_digit() {
    // python3-requests is another package than python3, whatever its version looks like.
    let (code, answer, _) = run("pyreq", &["python3-requests-2.31.all"], "foo,python3");
    assert_eq!((code, answer.as_str()), (3, "n"));
    let (code, answer, _) = run("pyreq-ok", &["python3-requests-2.31.all"], "foo,python3-requests");
    assert_eq!((code, answer.as_str()), (0, "y"));
    // The same in PackageKit's spelling, and with an epoch.
    let (code, answer, _) = run("pyreq-pk", &["python3-requests_2.31_all  Http"], "foo,python3");
    assert_eq!((code, answer.as_str()), (3, "n"));
    let (code, answer, _) = run("epoch", &["foo-1:2.0-1.amd64"], "foo");
    assert_eq!((code, answer.as_str()), (0, "y"));
}

#[test]
fn a_versioned_name_is_not_the_shorter_name() {
    // gcc-13 is its own package: allowing gcc does not let gcc-13 through, in rpm's or PackageKit's spelling.
    let (code, answer, out) = run("gcc13", &["gcc-13-13.2.0-1.fc45.x86_64"], "foo,gcc");
    assert_eq!((code, answer.as_str()), (3, "n"), "{out}");
    let (code, answer, _) = run("gcc13-pk", &["gcc-13_13.2.0-1.fc45_x86_64  GNU C"], "foo,gcc");
    assert_eq!((code, answer.as_str()), (3, "n"));
    let (code, answer, _) = run("gcc13-ok", &["gcc-13-13.2.0-1.fc45.x86_64"], "foo,gcc-13");
    assert_eq!((code, answer.as_str()), (0, "y"));
    // gcc itself, whose version starts with 13, is still gcc.
    let (code, answer, _) = run("gcc", &["gcc-13.2.0-1.fc45.x86_64"], "foo,gcc");
    assert_eq!((code, answer.as_str()), (0, "y"));
    // A package the system's records do not know is not allowed, whatever it starts with.
    let (code, answer, _) = run("unknown", &["foo-extra-1.0-1.fc45.x86_64"], "foo");
    assert_eq!((code, answer.as_str()), (3, "n"));
}

#[test]
fn a_plan_whose_list_is_not_indented_is_refused() {
    // The header, then the packages at the start of the line: no package was read, so nothing was checked.
    let dir = std::env::temp_dir().join(format!("penjing-pkcon-remove-flat-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bin = fake_pkcon(&dir, HEADER, &[]);
    let pkcon = std::fs::read_to_string(bin.join("pkcon")).unwrap();
    let flat = pkcon.replacen(
        &format!("echo \"{HEADER}\"\n"),
        &format!("echo \"{HEADER}\"\necho \"gnome-shell-49.1-1.fc45.x86_64\"\n"),
        1,
    );
    assert_ne!(pkcon, flat);
    std::fs::write(bin.join("pkcon"), flat).unwrap();
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/system/pkcon_remove.py");
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default());
    let o = Command::new("python3")
        .arg("-I")
        .arg(script)
        .args(["--allow", "foo", "--", "foo"])
        .env("PATH", path)
        .output()
        .unwrap();
    let answer = std::fs::read_to_string(dir.join("answer")).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!((o.status.code(), answer.trim()), (Some(3), "n"), "{}", String::from_utf8_lossy(&o.stdout));
}

/// A stand-in pkcon that prints `plan` byte for byte (after the resolve step), then the question; the answer it got.
fn run_raw(tag: &str, plan: &str, allow: &str) -> (i32, String, String) {
    let dir = std::env::temp_dir().join(format!("penjing-pkcon-raw-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bin = fake_pkcon(&dir, "", &[]);
    std::fs::write(dir.join("plan"), plan).unwrap();
    let script = format!(
        "#!/bin/sh\ncase \"$2\" in resolve) echo \"Installed    hello-2.12-1.fc43.x86_64 (installed:fedora)\"; exit 0;; esac\ncat '{}'\nprintf 'Proceed with changes? [N/y] '\nread a\necho \"$a\" > '{}'\n",
        dir.join("plan").display(),
        dir.join("answer").display()
    );
    std::fs::write(bin.join("pkcon"), script).unwrap();
    let py = Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/system/pkcon_remove.py");
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default());
    let pkg = allow.split(',').next().unwrap();
    let o = Command::new("python3")
        .arg("-I")
        .arg(py)
        .args(["--allow", allow, "--", pkg])
        .env("PATH", path)
        .output()
        .unwrap();
    let answer = std::fs::read_to_string(dir.join("answer")).unwrap_or_default().trim().to_string();
    let _ = std::fs::remove_dir_all(&dir);
    (o.status.code().unwrap_or(-1), answer, String::from_utf8_lossy(&o.stdout).into_owned())
}

const H: &str = "The following packages have to be removed:\n";

#[test]
fn a_plan_read_in_this_form_is_accepted() {
    // Progress lines before the header, pkcon's own lines and a blank line inside the list.
    let plan = format!(
        "Resolving   [=========================]\rTesting changes\n{H} hello-2.12-1.fc43.x86_64\tGreeting\n\nStatus:\tFinished\n"
    );
    let (code, answer, out) = run_raw("form-ok", &plan, "hello");
    assert_eq!((code, answer.as_str()), (0, "y"), "{out}");
}

#[test]
fn a_package_after_the_list_seemed_to_end_is_refused() {
    // (a) An unindented line after the packages: once the list silently ended there, and systemd went unread.
    let plan =
        format!("{H} hello-2.12-1.fc43.x86_64\tGreeting\nsystemd-257-1.fc43.x86_64\tSystem and service manager\n");
    let (code, answer, out) = run_raw("after-end", &plan, "hello");
    assert_eq!((code, answer.as_str()), (3, "n"), "{out}");
}

#[test]
fn a_summary_that_reads_like_the_header_is_a_package_line() {
    // (b) The header counts only as a whole line of its own: a summary saying "have to be removed" is no header.
    let plan =
        format!("{H} hello-2.12-1.fc43.x86_64\tGreeting\n systemd-257-1.fc43.x86_64\tThese have to be removed:\n");
    let (code, answer, out) = run_raw("summary-header", &plan, "hello");
    assert_eq!((code, answer.as_str()), (3, "n"), "{out}");
    let plan =
        " systemd-257-1.fc43.x86_64\tThe following packages have to be removed:\n hello-2.12-1.fc43.x86_64\tGreeting\n";
    let (code, answer, out) = run_raw("summary-only", plan, "hello");
    assert_eq!((code, answer.as_str()), (3, "n"), "{out}");
}

#[test]
fn a_carriage_return_in_the_list_is_refused() {
    // (c) Lines split by a lone \r: a terminal shows only what follows it, and systemd hid behind hello.
    let plan = format!("{H} hello-2.12-1.fc43.x86_64\tGreeting\rsystemd-257-1.fc43.x86_64\n");
    let (code, answer, out) = run_raw("cr", &plan, "hello");
    assert_eq!((code, answer.as_str()), (3, "n"), "{out}");
}

#[test]
fn text_inside_the_list_is_refused() {
    // (d) A blank line, a line of text, then more packages: the list is not read past the text, so it is refused.
    let plan = format!("{H} hello-2.12-1.fc43.x86_64\tGreeting\n\nAnd also:\n systemd-257-1.fc43.x86_64\tSystem\n");
    let (code, answer, out) = run_raw("text-inside", &plan, "hello");
    assert_eq!((code, answer.as_str()), (3, "n"), "{out}");
}

#[test]
fn a_name_with_a_number_is_its_own_package() {
    // foo and foo-2 both installed: foo-2-1.fc43 is foo-2 (the longest installed name), so allowing foo refuses it.
    let plan = format!("{H} foo-2-1.fc43.x86_64\tAnother\n");
    let (code, answer, out) = run_raw("foo2", &plan, "foo");
    assert_eq!((code, answer.as_str()), (3, "n"), "{out}");
    let (code, answer, out) = run_raw("foo2-ok", &plan, "foo-2");
    assert_eq!((code, answer.as_str()), (0, "y"), "{out}");
}
