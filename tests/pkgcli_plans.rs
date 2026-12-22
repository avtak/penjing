//! The system plugin on pkgcli (Ubuntu 26.04): a refused plan is an exit 3 for the caller, `remove` removes only what
//! PackageKit's plan names and says so only when the system's records agree, a failed look at the list after an update
//! is not "updated", and a null field in pkgcli's JSON is a missing one (review 20.12.2026). Stand-in tools on a PATH of
//! their own; nothing is installed or removed.

use std::path::{Path, PathBuf};
use std::process::Command;

/// A throwaway PATH: the basics, zypper (so system.sh takes the RPM path), an rpm that knows one package, foo, and
/// pkgcli with the given body. $L is the folder itself; `installed` in it marks foo as installed.
fn lab(tag: &str, pkgcli: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("penjing-plans-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("bin")).unwrap();
    std::fs::create_dir_all(d.join("prefix")).unwrap();
    for t in [
        "bash", "sh", "env", "python3", "cat", "grep", "sed", "awk", "head", "tail", "sort", "cut", "tr", "comm",
        "dirname", "sleep", "rm", "touch", "mktemp", "stat", "uname", "wc", "readlink",
    ] {
        if let Some(p) = std::env::var("PATH").unwrap().split(':').map(|d| Path::new(d).join(t)).find(|p| p.is_file()) {
            std::os::unix::fs::symlink(p, d.join("bin").join(t)).unwrap();
        }
    }
    stub(&d, "zypper", "exit 0");
    stub(
        &d,
        "rpm",
        &format!(
            "case \"$1\" in\n  -qa) echo foo ;;\n  *) n=\"${{*: -1}}\"; if [ -e {0}/installed ] && [ \"$n\" = foo ]; then echo foo; exit 0; fi\n     echo \"package $n is not installed\"; exit 1 ;;\nesac",
            d.display()
        ),
    );
    let l = d.display();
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

/// The plugin with the given arguments, on the lab's PATH only; (exit code, stdout, stderr).
fn plugin(lab: &Path, args: &[&str]) -> (i32, String, String) {
    let o = Command::new("bash")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/system/system.sh"))
        .args(args)
        .env("HOME", lab)
        .env("PATH", lab.join("bin"))
        .env("PENJING_NO_PROMPT", "1")
        .output()
        .unwrap();
    (
        o.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&o.stdout).into_owned(),
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

/// pkcon_ask.py with the given arguments on the lab's PATH; (exit code, stdout).
fn ask(lab: &Path, args: &[&str]) -> (i32, String) {
    let o = Command::new("python3")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/system/pkcon_ask.py"))
        .args(args)
        .env("PATH", lab.join("bin"))
        .output()
        .unwrap();
    (o.status.code().unwrap_or(-1), String::from_utf8_lossy(&o.stdout).into_owned())
}

/// A removal plan that also takes chrony out: refused by pkcon_ask.py, for every caller.
/// Reading the list asks nothing: on a terminal of the developer's own the question would wait there for ever.
const REFUSED_PLAN: &str = "case \"$*\" in *list-updates*) ;; *update*) echo 'The following packages have to be removed:'; echo ' chrony-4.5-1.amd64 time'; \
    ask 'Proceed with changes?'; echo 'The transaction did not proceed.' ;; esac";

#[test]
fn a_refused_plan_is_exit_3_for_the_caller_and_a_plan_read_only_is_not() {
    let d = lab("refuse", REFUSED_PLAN);
    let (code, out) = ask(&d, &["update", "curl;8.1;amd64;r"]);
    assert_eq!(code, 3, "{out}");
    assert!(out.contains("not done") && out.contains("remove, replace or downgrade"), "{out}");
    assert_eq!(read(&d, "answers"), "n\n");
    let _ = std::fs::remove_dir_all(&d);

    // --plan answers "n" to everything on purpose: reading a plan is not a refusal.
    let d = lab("plan", REFUSED_PLAN);
    let (code, _) = ask(&d, &["--plan", "update", "curl;8.1;amd64;r"]);
    assert_eq!(code, 0);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn remove_removes_only_what_the_plan_names_and_says_so_when_it_is_gone() {
    let d = lab(
        "remove-ok",
        "case \"$*\" in *remove*) echo 'The following packages have to be removed:'; echo ' foo-1.0-1.amd64 the app'; \
        ask 'Proceed with changes?'; [ \"$a\" = y ] && rm -f $L/installed; echo 'Removed' ;; esac",
    );
    std::fs::write(d.join("installed"), "").unwrap();
    let (code, out, err) = plugin(&d, &["remove", "foo"]);
    assert_eq!(code, 0, "{out} {err}");
    assert_eq!(out.trim(), r#"{"removed":["foo"]}"#);
    assert!(!d.join("installed").exists(), "foo is still there: {err}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn remove_is_not_reported_when_the_package_is_still_there() {
    // PackageKit says "y" to the plan and the package stays (a stuck removal): not "removed".
    let d = lab(
        "remove-stay",
        "case \"$*\" in *remove*) echo 'The following packages have to be removed:'; echo ' foo-1.0-1.amd64 the app'; \
        ask 'Proceed with changes?'; echo 'Removed' ;; esac",
    );
    std::fs::write(d.join("installed"), "").unwrap();
    let (code, out, err) = plugin(&d, &["remove", "foo"]);
    assert_ne!(code, 0, "{out} {err}");
    assert!(!out.contains("removed\":[\"foo"), "{out}");
    assert!(err.contains("still installed"), "{err}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_update_is_not_done_when_the_list_cannot_be_read_afterwards() {
    // The lists are read: before (1), for the names (2), afterwards (3, which fails).
    let d = lab(
        "after",
        "case \"$*\" in\n  *list-updates*) n=$(cat $L/listed 2>/dev/null || echo 0); n=$((n+1)); echo $n > $L/listed\n    if [ $n -le 2 ]; then echo '{\"name\":\"curl\",\"version\":\"8.18.0-1\",\"arch\":\"amd64\",\"repo\":\"r\",\"state\":\"normal\"}'\n    else echo '{\"error\":\"Failed to connect to PackageKit: no reply\"}'; exit 1; fi ;;\nesac",
    );
    let (code, out, err) = plugin(&d, &["update", "curl"]);
    assert_eq!(code, 0, "{out} {err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap_or_else(|e| panic!("{e}: {out} {err}"));
    assert_eq!(v["updated"], serde_json::json!([]), "{out}");
    assert_eq!(v["failed"][0]["id"], "curl", "{out}");
    let _ = std::fs::remove_dir_all(&d);
}

/// The same on Ubuntu and Debian, where the list is apt's own (`apt list --upgradable`).
#[test]
fn with_apt_a_list_that_cannot_be_read_is_not_an_empty_one() {
    // `works` looks at the list succeed, then apt fails. The list after the update is empty when `emptied` says so.
    let ubuntu = |tag: &str, works: u32, pkgcli: &str| {
        let d = lab(tag, pkgcli);
        std::fs::remove_file(d.join("bin/zypper")).unwrap();
        stub(&d, "apt-get", "exit 0");
        stub(&d, "dpkg-query", "exit 1");
        stub(
            &d,
            "apt",
            &format!(
                "L={}\ncase \"$*\" in *--upgradable*) n=$(cat $L/looks 2>/dev/null || echo 0); n=$((n+1)); echo $n > $L/looks\n  [ $n -le {works} ] || exit 100\n  echo 'Listing...'; [ -e $L/emptied ] || echo 'curl/noble-updates 8.5.0-2 amd64 [upgradable from: 8.5.0-1]' ;; esac",
                d.display()
            ),
        );
        d
    };
    let json = |out: &str, err: &str| -> serde_json::Value {
        serde_json::from_str(out).unwrap_or_else(|e| panic!("{e}: {out} {err}"))
    };
    // The second look fails: not "updated".
    let d = ubuntu("apt-after", 1, "");
    let (_, out, err) = plugin(&d, &["update", "curl"]);
    let v = json(&out, &err);
    assert_eq!(v["updated"], serde_json::json!([]), "{out}");
    assert!(v["failed"][0]["error"].as_str().unwrap().contains("could not look again"), "{out}");
    let _ = std::fs::remove_dir_all(&d);
    // The plan is refused: nothing was installed, even if the list is empty afterwards.
    let d = ubuntu("apt-refused", 9, &format!("{REFUSED_PLAN}; touch $L/emptied"));
    let (_, out, err) = plugin(&d, &["update", "curl"]);
    let v = json(&out, &err);
    assert_eq!(v["updated"], serde_json::json!([]), "{out}");
    // It names the package and the command, not only the log.
    let e = v["failed"][0]["error"].as_str().unwrap();
    assert!(
        e.contains("not done: it would remove or replace chrony, and") && e.ends_with("sudo apt full-upgrade"),
        "{e}"
    );
    assert_eq!(v["failed"].as_array().unwrap().len(), 1, "and PackageKit's own words are not a second failure: {out}");
    let _ = std::fs::remove_dir_all(&d);
    // The very first look fails: an error, for the check and for the update.
    for args in [&["check"][..], &["update", "curl"]] {
        let d = ubuntu("apt-first", 0, "");
        let (code, out, err) = plugin(&d, args);
        assert!(code != 0 && out.is_empty() && !err.is_empty(), "{args:?}: {out} {err}");
        let _ = std::fs::remove_dir_all(&d);
    }
    // And an update that works still counts.
    let d = ubuntu(
        "apt-good",
        9,
        "case \"$*\" in *update*) [ \"${*#*list-updates}\" = \"$*\" ] && touch $L/emptied ;; esac",
    );
    let (_, out, err) = plugin(&d, &["update", "curl"]);
    assert_eq!(json(&out, &err)["updated"], serde_json::json!(["curl"]), "{out} {err}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_null_field_in_pkgcli_json_is_a_missing_one_and_no_rpm_text_is_a_version() {
    let d = lab(
        "null",
        "case \"$*\" in *list-updates*) echo '{\"name\":\"curl\",\"version\":\"8.18.0-1\",\"arch\":null,\"repo\":\"ubuntu\",\"state\":\"normal\"}' ;; esac",
    );
    let (code, out, err) = plugin(&d, &["check"]);
    assert_eq!(code, 0, "{out} {err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap_or_else(|e| panic!("{e}: {out} {err}"));
    assert_eq!(v["updates"][0]["id"], "curl", "{out}");
    // rpm -q says "package curl is not installed" on stdout: that is no installed version.
    assert!(v["updates"][0]["installed"].is_null(), "{out}");
    let _ = std::fs::remove_dir_all(&d);
}
