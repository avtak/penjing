//! Updates that must not pass for success (review 20.12.2026): a program that does not finish or is missing is a failed
//! result, npm is never run with no package name, a pipx tool from git is not checked against PyPI, a snap list that
//! cannot be read after the refresh is not "refreshed", and a startup job that does not start is not "running again".
//! Stand-in tools on a PATH of their own; nothing is installed or changed.

use std::path::{Path, PathBuf};
use std::process::Command;

fn lab(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("penjing-guards-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("bin")).unwrap();
    for t in [
        "bash", "sh", "env", "python3", "cat", "grep", "sed", "awk", "head", "tail", "sort", "cut", "tr", "comm",
        "dirname", "sleep", "rm", "touch", "mktemp", "stat", "uname", "wc", "readlink", "mkdir", "ln", "basename",
    ] {
        if let Some(p) = std::env::var("PATH").unwrap().split(':').map(|d| Path::new(d).join(t)).find(|p| p.is_file()) {
            std::os::unix::fs::symlink(p, d.join("bin").join(t)).unwrap();
        }
    }
    d
}

fn stub(lab: &Path, name: &str, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    let f = lab.join("bin").join(name);
    std::fs::write(&f, format!("#!/bin/bash\nL={}\n{body}\n", lab.display())).unwrap();
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn read(lab: &Path, f: &str) -> String {
    std::fs::read_to_string(lab.join(f)).unwrap_or_default()
}

/// Counts the calls of one kind: prints the first `$1` of them, then the count in the file named `$2`.
const COUNT: &str = "n=$(cat $L/$2 2>/dev/null || echo 0); n=$((n+1)); echo $n > $L/$2";

#[test]
fn a_program_that_does_not_finish_or_is_missing_is_a_failed_result() {
    let d = lab("run");
    let plugins = Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins").display().to_string();
    let script = format!(
        "import sys; sys.path.insert(0, '{plugins}'); import common_dev as c\n\
         print('slow', c.run(['sleep', '5'], timeout=1).returncode)\n\
         print('missing', c.run(['no-such-program-penjing']).returncode)\n"
    );
    let o = Command::new("python3").arg("-I").arg("-c").arg(&script).env("PATH", d.join("bin")).output().unwrap();
    let out = String::from_utf8_lossy(&o.stdout).into_owned();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(out.contains("slow 124") && out.contains("missing 127"), "{out}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn npm_with_nothing_left_to_install_installs_nothing() {
    // The first `npm outdated` lists cowsay; the second, taken before the install, lists nothing. npm install -g with no
    // name would install the folder it runs in: it is not run at all.
    let d = lab("npm");
    std::fs::create_dir_all(d.join("prefix")).unwrap();
    stub(
        &d,
        "npm",
        "case \"$*\" in\n  *outdated*) if [ -e $L/outdated ]; then echo '{}'; else touch $L/outdated; \
        echo '{\"cowsay\":{\"current\":\"1.0.0\",\"latest\":\"1.1.0\"}}'; fi ;;\n  *prefix*) echo $L/prefix ;;\n\
        *install*) echo \"$*\" >> $L/calls ;;\nesac",
    );
    let o = Command::new("python3")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/npm/npm.py"))
        .args(["update", "cowsay"])
        .env("PATH", d.join("bin"))
        .env("PENJING_WAIT_DAYS", "0")
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(read(&d, "calls"), "", "npm install ran with nothing to install");
    let _ = std::fs::remove_dir_all(&d);
}

/// Penjing's advice for a global folder of root's is one in the home folder, which npm makes with the first install: it
/// is not refused for not being there (a fresh Fedora, 22.12.2026). A folder that is root's still is, and the answer
/// says why.
#[test]
fn npm_uses_a_global_folder_that_is_not_there_yet() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let d = lab("npm-new");
    stub(
        &d,
        "npm",
        "case \"$*\" in\n  \"ls -g\"*) if [ -e $L/new/cowsay ]; then echo '{\"dependencies\":{\"cowsay\":{\"version\":\"1.0.0\"}}}'; \
        else echo '{}'; fi ;;\n  *prefix*) cat $L/where ;;\n  *install*) mkdir -p $L/new; touch $L/new/cowsay ;;\nesac",
    );
    let restore = |prefix: &str| {
        std::fs::write(d.join("where"), d.join(prefix).display().to_string()).unwrap();
        let o = Command::new("python3")
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/npm/npm.py"))
            .args(["restore", "cowsay"])
            .env("PATH", d.join("bin"))
            .output()
            .unwrap();
        String::from_utf8_lossy(&o.stdout).into_owned()
    };
    // Root may write anywhere, and the release is built as root.
    if std::fs::metadata(&d).unwrap().uid() != 0 {
        std::fs::create_dir_all(d.join("roots")).unwrap();
        std::fs::set_permissions(d.join("roots"), std::fs::Permissions::from_mode(0o555)).unwrap();
        let out = restore("roots");
        assert!(out.contains("belongs to root") && out.contains("npm config set prefix"), "{out}");
        assert!(!d.join("new").exists());
    }
    let out = restore("new/global");
    assert!(out.contains("\"installed\": [\"cowsay\"]"), "{out}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_pipx_tool_from_git_is_not_checked_against_pypi() {
    // httpie came from the index, gitool from git. gitool's environment has no python here: it must not be asked.
    let d = lab("pipx");
    let venv = d.join("venvs/httpie/bin");
    std::fs::create_dir_all(&venv).unwrap();
    script(&venv.join("python"), "echo \"$0\" >> $L/pip; echo '{\"install\":[]}'", &d);
    const LIST: &str = r#"{"venvs":{"httpie":{"metadata":{"main_package":{"package":"httpie","package_version":"3.2.1","package_or_url":"httpie"}}},"gitool":{"metadata":{"main_package":{"package":"gitool","package_version":"0.1","package_or_url":"git+https://example.invalid/gitool.git"}}}}}"#;
    stub(
        &d,
        "pipx",
        &format!("case \"$*\" in\n  *PIPX_LOCAL_VENVS*) echo $L/venvs ;;\n  *list*) printf '%s' '{LIST}' ;;\nesac"),
    );
    let o = Command::new("python3")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/pipx/pipx.py"))
        .arg("check")
        .env("PATH", d.join("bin"))
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&o.stderr).into_owned();
    assert!(o.status.success(), "{err}");
    assert!(read(&d, "pip").contains("httpie/bin/python"), "httpie was not checked");
    assert!(!read(&d, "pip").contains("gitool"), "{}", read(&d, "pip"));
    let _ = std::fs::remove_dir_all(&d);
}

/// A script at `path` (not on PATH), with the same $L as the stand-ins.
fn script(path: &Path, body: &str, lab: &Path) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::write(path, format!("#!/bin/bash\nL={}\n{body}\n", lab.display())).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn a_snap_list_that_cannot_be_read_after_the_refresh_is_not_updated() {
    let d = lab("snap");
    // Before (call 1) lists foo; after the refresh (call 2) the list cannot be read.
    stub(
        &d,
        "snap",
        &format!(
            "case \"$*\" in\n  \"refresh --list\") {COUNT}\n    if [ \"$n\" -le 1 ]; then printf 'Name Version Rev Size Publisher Notes\\nfoo 2.0 5 1MB pub -\\n'; else exit 1; fi ;;\n  refresh*) echo \"$*\" >> $L/calls ;;\nesac",
            COUNT = COUNT.replace("$2", "listed")
        ),
    );
    let o = Command::new("bash")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/snap/snap.sh"))
        .args(["update", "foo"])
        .env("PATH", d.join("bin"))
        .env("HOME", &d)
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&o.stdout).into_owned();
    assert!(o.status.success(), "{out}{}", String::from_utf8_lossy(&o.stderr));
    let v: serde_json::Value = serde_json::from_str(&out).unwrap_or_else(|e| panic!("{e}: {out}"));
    assert_eq!(v["updated"], serde_json::json!([]), "{out}");
    assert_eq!(v["failed"][0]["id"], "foo", "{out}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_startup_job_that_does_not_start_is_not_reported_as_running() {
    // `systemctl enable --now` enables the unit and then fails to start it: is-enabled says enabled.
    let d = lab("startup");
    let units = d.join(".config/systemd/user");
    std::fs::create_dir_all(&units).unwrap();
    std::fs::write(
        units.join("foo.service"),
        "[Unit]\nDescription=Foo\n[Service]\nExecStart=/bin/false\n[Install]\nWantedBy=default.target\n",
    )
    .unwrap();
    stub(
        &d,
        "systemctl",
        "case \"$*\" in\n  *is-enabled*) if [ -e $L/enabled ]; then echo enabled; else echo disabled; exit 1; fi ;;\n  *enable*) touch $L/enabled; echo 'Job failed' >&2; exit 1 ;;\n  *show*) echo Foo ;;\nesac",
    );
    let o = Command::new("bash")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/startup/startup.sh"))
        .args(["set", "job:foo.service", "on"])
        .env("PATH", d.join("bin"))
        .env("HOME", &d)
        .env("XDG_CONFIG_HOME", d.join(".config"))
        .output()
        .unwrap();
    let out = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    assert!(!o.status.success(), "{out}");
    assert!(out.contains("did not start") && !out.contains("running again"), "{out}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn firmware_waits_for_a_charger_on_any_plug() {
    let d = lab("fwupd");
    stub(&d, "fwupdmgr", "echo \"$*\" >> $L/calls");
    let power = d.join("power");
    let supplies = |list: &[(&str, &str)]| {
        let _ = std::fs::remove_dir_all(&power);
        for (i, (kind, online)) in list.iter().enumerate() {
            let p = power.join(format!("s{i}"));
            std::fs::create_dir_all(&p).unwrap();
            std::fs::write(p.join("type"), kind).unwrap();
            std::fs::write(p.join("online"), online).unwrap();
        }
        let _ = std::fs::remove_file(d.join("calls"));
        let o = Command::new("bash")
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/fwupd/fwupd.sh"))
            .arg("update")
            .env("PATH", d.join("bin"))
            .env("PENJING_POWER_DIR", &power)
            .output()
            .unwrap();
        assert_eq!(o.status.success(), read(&d, "calls").contains("update"), "{}", String::from_utf8_lossy(&o.stderr));
        o.status.success()
    };
    assert!(supplies(&[("Battery", ""), ("Mains", "1")]));
    assert!(!supplies(&[("Battery", ""), ("Mains", "0")]), "on battery");
    assert!(!supplies(&[("Battery", ""), ("Mains", "0"), ("USB", "0")]), "on battery, with empty USB-C ports");
    assert!(supplies(&[("Battery", ""), ("Mains", "0"), ("USB", "0"), ("USB", "1")]), "charging over USB-C");
    assert!(supplies(&[("USB", "0"), ("USB", "0")]), "a desktop's USB-C ports say nothing about its power");
    assert!(supplies(&[]), "a desktop");
    let _ = std::fs::remove_dir_all(&d);
}

/// The Arch plugin's own look at the plan, before the root helper's (tests/root_jobs.rs has the same cases for that one).
#[test]
fn the_arch_plan_is_read_or_refused() {
    let d = lab("archplan");
    let ask = |plan: &str, info: &str, have: &str| {
        stub(&d, "pacman", &format!("case \"$1\" in\n  -Sup) {plan} ;;\n  -Si) {info} ;;\n  -Qq) {have} ;;\nesac"));
        let script = "eval \"$(sed -n '/^replaced_by_upgrade()/,/^}/p' \"$1\")\"; replaced_by_upgrade /nowhere";
        let o = Command::new("bash")
            .args(["-uo", "pipefail", "-c", script, "x"])
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/pacman/pacman.sh"))
            .env("PATH", d.join("bin"))
            .output()
            .unwrap();
        (o.status.success(), String::from_utf8_lossy(&o.stdout).trim().to_string())
    };
    let info = "printf 'Name      : new\\nReplaces  : old>=1  other\\n'";
    assert_eq!(ask("echo new", info, "[ \"$3\" = old ] && echo old"), (true, "old new".into()));
    assert_eq!(ask("echo new", info, "echo new"), (true, "".into()), "only provided, by the package itself");
    assert_eq!(ask(":", info, "exit 1"), (true, "".into()));
    assert!(!ask("exit 1", info, "exit 1").0, "no plan");
    assert!(!ask("echo new", "exit 1", "exit 1").0, "half a plan");
    let _ = std::fs::remove_dir_all(&d);
}
