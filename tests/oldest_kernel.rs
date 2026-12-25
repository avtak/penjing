//! A kernel update on Fedora: with three kernels there, the new one takes the oldest away. That is no surprise, and
//! refusing it held up every system update (0.4.0 on Fedora 45, 25.12.2026). Anything else in the plan still is one.
//! Stand-in tools on a PATH of their own; nothing is installed or removed.

use std::path::{Path, PathBuf};
use std::process::Command;

const INSTALLED: &str = "The following packages have to be installed:
 kernel_7.3.11-300.fc45.x86_64\tThe Linux kernel
 kernel-core_7.3.11-300.fc45.x86_64\tThe Linux kernel
 kernel-modules_7.3.11-300.fc45.x86_64\tkernel modules to match the core kernel
";
const REMOVED: &str = "The following packages have to be removed:
 kernel_7.3.8-300.fc45.x86_64\tThe Linux kernel
 kernel-core_7.3.8-300.fc45.x86_64\tThe Linux kernel
 kernel-modules_7.3.8-300.fc45.x86_64\tkernel modules to match the core kernel
";
const UPDATED: &str = "The following packages have to be updated:
 autocorr-en_1:26.8.4.1-1.fc45.noarch\tEnglish auto-correction rules
 git_2.98.0-1.fc45.x86_64\tFast Version Control System
";

/// rpm: the kernel's packages may be there in several versions, by their own word; versions compare as `sort -V` does.
const RPM: &str = r#"case "$*" in
  *--provides*kernel*) echo 'installonlypkg(kernel)' ;;
  *--provides*) echo other ;;
  *vercmp*) v=$(sed -E 's/.*vercmp\("([^"]*)", "([^"]*)".*/\1 \2/' <<<"$2"); a=${v% *}; b=${v#* }
    [ "$a" != "$b" ] && [ "$(printf '%s\n%s\n' "$a" "$b" | sort -V | tail -n 1)" = "$a" ] && echo 1 || echo 0 ;;
  *) echo 1.0-1 ;;
esac"#;

fn lab(tag: &str, plan: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let d = std::env::temp_dir().join(format!("penjing-kernel-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("bin")).unwrap();
    std::fs::write(d.join("plan"), plan).unwrap();
    for t in [
        "bash", "sh", "env", "python3", "cat", "grep", "sed", "awk", "head", "tail", "sort", "cut", "tr", "comm",
        "dirname", "sleep", "rm", "touch", "timeout",
    ] {
        let p = std::env::var("PATH").unwrap().split(':').map(|d| Path::new(d).join(t)).find(|p| p.is_file()).unwrap();
        std::os::unix::fs::symlink(p, d.join("bin").join(t)).unwrap();
    }
    let pkgcli = format!(
        "L={}\ncase \"$*\" in\n  *list-updates*) [ -e $L/done ] || echo '{{\"name\":\"git\",\"version\":\"2.98.0-1.fc45\",\"arch\":\"x86_64\",\"repo\":\"updates\",\"state\":\"normal\"}}' ;;\n  \
         *update*) cat $L/plan; printf 'Proceed with changes? [N/y] ' > /dev/tty; read -r a < /dev/tty; echo \"$a\" >> $L/answers\n    [ \"$a\" = y ] && touch $L/done ;;\nesac",
        d.display()
    );
    for (name, body) in [("zypper", "exit 0"), ("rpm", RPM), ("pkgcli", &pkgcli)] {
        let f = d.join("bin").join(name);
        std::fs::write(&f, format!("#!/bin/bash\n{body}\n")).unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    d
}

/// `system.sh update` with this plan: what was answered, and the plugin's result.
fn update(tag: &str, plan: &str) -> (String, serde_json::Value) {
    let d = lab(tag, plan);
    let o = Command::new("bash")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/system/system.sh"))
        .arg("update")
        .env("HOME", &d)
        .env("PATH", d.join("bin"))
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&o.stderr);
    let v = serde_json::from_slice(&o.stdout).unwrap_or_else(|e| panic!("{e}: {err}"));
    let answers = std::fs::read_to_string(d.join("answers")).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&d);
    (answers, v)
}

/// oldest_kernels() itself, with this kernel running.
fn agrees(tag: &str, running: &str, plan: &str) -> bool {
    let d = lab(tag, plan);
    let code = "import collections, sys; sys.path.insert(0, sys.argv[1]); import pkcon_ask as p\n\
                p.os.uname = lambda: collections.namedtuple('U', 'release')(sys.argv[2])\n\
                print(p.oldest_kernels(open(sys.argv[3], 'rb').read()))";
    let o = Command::new("python3")
        .args(["-B", "-c", code])
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/system"))
        .arg(running)
        .arg(d.join("plan"))
        .env("PATH", d.join("bin"))
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&d);
    match String::from_utf8_lossy(&o.stdout).trim() {
        "True" => true,
        "False" => false,
        _ => panic!("{}", String::from_utf8_lossy(&o.stderr)),
    }
}

#[test]
fn a_new_kernel_may_take_the_oldest_away() {
    let (answers, v) = update("ok", &format!("{INSTALLED}{REMOVED}{UPDATED}"));
    assert_eq!(answers, "y\n", "{v}");
    assert_eq!(v["updated"], serde_json::json!(["git"]), "{v}");
    assert_eq!(v["failed"], serde_json::json!([]), "{v}");
}

#[test]
fn another_package_that_goes_with_it_is_still_refused_and_named_first() {
    let (answers, v) = update("chrony", &format!("{INSTALLED}{REMOVED} chrony_4.8-1.fc45.x86_64\ttime\n{UPDATED}"));
    assert_eq!(answers, "n\n", "{v}");
    let e = v["failed"][0]["error"].as_str().unwrap();
    assert!(e.contains("it would remove or replace chrony, kernel,"), "{e}");
}

#[test]
fn only_the_oldest_kernel_and_only_when_the_plan_is_read_whole() {
    let now = "7.3.10-300.fc45.x86_64";
    assert!(agrees("plain", now, &format!("{INSTALLED}{REMOVED}{UPDATED}Proceed with changes? [N/y] ")));
    let dashes = format!("{INSTALLED}{REMOVED}").replace('_', "-").replace("x86-64", "x86_64");
    assert!(agrees("dashes", now, &dashes), "pkcon may write name-version");
    // The running kernel, a kernel nothing replaces, and a newer one going for an older one.
    assert!(!agrees("running", "7.3.8-300.fc45.x86_64", &format!("{INSTALLED}{REMOVED}")));
    assert!(!agrees("alone", now, REMOVED));
    assert!(!agrees("back", now, &format!("{INSTALLED}{REMOVED}").replace("7.3.11", "7.3.7")));
    // A package the system keeps once, even in this same shape.
    assert!(!agrees("once", now, &format!("{INSTALLED}{REMOVED}").replace("kernel", "systemd")));
    // Something replaced or downgraded beside it, and a line that cannot be read.
    for more in [
        "The following packages have to be obsoleted:\n foo_1-1.fc45.x86_64\tfoo\n",
        "The following packages have to be downgraded:\n foo_1-1.fc45.x86_64\tfoo\n",
        " foo\n",
        "foo_1-1.fc45.x86_64\n",
    ] {
        assert!(!agrees("more", now, &format!("{INSTALLED}{REMOVED}{more}")), "{more}");
    }
    // A driver built for the kernel that goes goes with it; one for another kernel does not.
    let kmod =
        |k: &str| format!("{INSTALLED}{REMOVED} kmod-nvidia-{k}.fc45.x86_64-3:580.119.02-1.fc45.x86_64\tdriver\n");
    assert!(agrees("kmod", now, &kmod("7.3.8-300")));
    assert!(!agrees("kmod-other", now, &kmod("7.3.9-300")));
}
