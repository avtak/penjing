//! The system plugin where PackageKit brings pkgcli and no pkcon (Ubuntu 26.04): the updates are read from its JSON, an
//! error is never "up to date", an update names the very package listed, its question is answered, a plan that would
//! remove something is refused, and a question that cannot be answered ends the run. A stand-in pkgcli on a PATH of its
//! own, with the words of PackageKit 1.3.4 (client/pkgcli.c, pk-task-text.c); nothing is installed.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

fn lab(tag: &str, pkgcli: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("penjing-pkgcli-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("bin")).unwrap();
    for t in [
        "bash", "sh", "env", "python3", "cat", "grep", "sed", "awk", "head", "tail", "sort", "cut", "tr", "comm",
        "dirname", "sleep", "rm", "touch", "timeout",
    ] {
        let p = std::env::var("PATH").unwrap().split(':').map(|d| Path::new(d).join(t)).find(|p| p.is_file()).unwrap();
        std::os::unix::fs::symlink(p, d.join("bin").join(t)).unwrap();
    }
    // zypper's path: the plain one. rpm says what is installed.
    stub(&d, "zypper", "exit 0");
    stub(&d, "rpm", "echo 1.0-1");
    // Every call is written down; the question is read from the terminal, as pk_readline_unbuffered does.
    stub(
        &d,
        "pkgcli",
        &format!(
            "echo \"$*\" >> {0}/calls\nL={0}\nask() {{ printf '%s [N/y] ' \"$1\" > /dev/tty; read -r a < /dev/tty; echo \"$a\" >> $L/answers; }}\n{pkgcli}",
            d.display()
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

fn run(lab: &Path, args: &[&str]) -> (Option<serde_json::Value>, String) {
    let o = Command::new("bash")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/system/system.sh"))
        .args(args)
        .env("HOME", lab)
        .env("PATH", lab.join("bin"))
        .output()
        .unwrap();
    (serde_json::from_slice(&o.stdout).ok(), String::from_utf8_lossy(&o.stderr).into_owned())
}

fn read(lab: &Path, f: &str) -> String {
    std::fs::read_to_string(lab.join(f)).unwrap_or_default()
}

const LIST: &str = r#"
case "$*" in
  *list-updates*)
    [ -e $L/done ] || echo '{"name":"curl","version":"8.18.0-1ubuntu2","arch":"amd64","repo":"ubuntu-resolute-updates-main","state":"security"}'
    echo '{"name":"g++","version":"4:15.2.0-5","arch":"amd64","repo":"ubuntu-resolute-main","state":"normal"}'
    echo '{"name":"held","version":"2","arch":"all","repo":"x","state":"blocked"}' ;;
"#;

#[test]
fn updates_are_read_from_json_and_an_error_is_an_error() {
    let d = lab("list", &format!("{LIST}esac"));
    let (v, err) = run(&d, &["check"]);
    let v = v.unwrap_or_else(|| panic!("{err}"));
    let got: Vec<(&str, &str)> = v["updates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|u| (u["id"].as_str().unwrap(), u["available"].as_str().unwrap()))
        .collect();
    assert_eq!(got, [("curl", "8.18.0-1ubuntu2"), ("g++", "4:15.2.0-5")], "a blocked one is left out");
    assert!(read(&d, "calls").starts_with("--quiet --no-color refresh force\n"), "{}", read(&d, "calls"));
    let _ = std::fs::remove_dir_all(&d);

    let d = lab(
        "listerr",
        "case \"$*\" in *list-updates*) echo '{\"error\":\"Failed to connect to PackageKit: no reply\"}'; exit 1;; esac",
    );
    let (v, err) = run(&d, &["check"]);
    assert!(v.is_none() && err.contains("Failed to connect to PackageKit"), "{v:?} {err}");
    let _ = std::fs::remove_dir_all(&d);

    // A refresh that fails ends the check too (5 is "nothing to do" for pkcon only).
    let d = lab("refresh", "case \"$*\" in *refresh*) echo 'Error: no network' >&2; exit 5;; esac");
    let (v, err) = run(&d, &["check"]);
    assert!(v.is_none() && err.contains("no network"), "{v:?} {err}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_update_names_the_package_listed_and_answers_the_question() {
    let d = lab(
        "update",
        &format!(
            "{LIST}  *update*)\n    echo 'The following packages have to be updated:'\n    echo ' curl-8.18.0-1ubuntu2.amd64\tcommand line tool'\n    ask 'Proceed with changes?'\n    [ \"$a\" = y ] && touch $L/done\n    printf 'Updating [██████████████      ]  70%%\\r\\033[K▲ curl 8.18.0-1ubuntu2.amd64 [ubuntu-resolute-updates-main]\\n' ;;\nesac"
        ),
    );
    let (v, err) = run(&d, &["update", "curl"]);
    let v = v.unwrap_or_else(|| panic!("{err}"));
    assert_eq!(v["updated"], serde_json::json!(["curl"]), "{v} {err}");
    assert_eq!(v["failed"], serde_json::json!([]), "{v} {err}");
    assert!(
        read(&d, "calls").contains("--no-color update curl;8.18.0-1ubuntu2;amd64;ubuntu-resolute-updates-main\n"),
        "{}",
        read(&d, "calls")
    );
    assert_eq!(read(&d, "answers"), "y\n");
    assert!(err.contains("Updated curl 8.18.0-1ubuntu2.amd64") && !err.contains('█'), "{err}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_plan_that_removes_something_is_refused() {
    let d = lab(
        "removes",
        &format!(
            "{LIST}  *update*)\n    echo 'The following packages have to be removed:'\n    echo ' systemd-timesyncd-257.amd64\ttime'\n    ask 'Proceed with changes?'\n    echo 'The transaction did not proceed.' ;;\nesac"
        ),
    );
    let (v, err) = run(&d, &["update", "curl"]);
    let v = v.unwrap_or_else(|| panic!("{err}"));
    assert_eq!(read(&d, "answers"), "n\n");
    assert_eq!(v["updated"], serde_json::json!([]), "{v}");
    assert_eq!(v["failed"][0]["id"], "curl", "{v}");
    assert!(err.contains("would also remove") && err.contains("systemd-timesyncd"), "{err}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_install_never_removes_unused_packages_and_never_waits_for_a_choice() {
    let d = lab(
        "install",
        "case \"$*\" in *install*)\n  echo 'More than one package matches:'\n  echo '1. vim-9.amd64 [a]'\n  printf 'Please choose the correct package: ' > /dev/tty\n  read -r a < /dev/tty\n  echo \"choice $a\" >> $L/answers\n  echo 'Error: User aborted selection' >&2\n  exit 4;;\nesac",
    );
    let start = Instant::now();
    let o = Command::new("python3")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/system/pkcon_ask.py"))
        .args(["install", "vim"])
        .env("PATH", d.join("bin"))
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&o.stdout);
    assert!(!o.status.success() && text.contains("more than one package"), "{text}");
    assert_eq!(read(&d, "answers"), "choice 0\n");
    assert_eq!(read(&d, "calls"), "--no-color install --no-autoremove vim\n");
    assert!(start.elapsed() < Duration::from_secs(30));
    let _ = std::fs::remove_dir_all(&d);
}

/// What is answered when a name fits several packages, with each tool's own words (Sublime Text, real installs in
/// Ubuntu and Debian). "none": the question ended with no number.
fn chosen(tool: &str, tag: &str, names: &[&str], list: &str) -> String {
    // pkcon (pk_console_get_number) asks again until the number fits, or until the input ends.
    let body = format!(
        "case \"$*\" in *install*)\n  echo 'More than one package matches:'\n  printf '{list}'\n  \
         printf 'Please choose the correct package: '\n  a=none\n  while IFS= read -r x; do\n    \
         [ {tool} = pkgcli ] || [ \"$x\" -gt 0 ] && {{ a=$x; break; }}\n    printf 'Please enter a number from 1 to 3: '\n  done\n  \
         [ \"$a\" = 0 ] && a=none\n  echo \"$a\" >> $L/answers ;;\nesac"
    );
    let d = lab(tag, &body);
    if tool == "pkcon" {
        std::fs::rename(d.join("bin/pkgcli"), d.join("bin/pkcon")).unwrap();
    }
    std::fs::remove_file(d.join("bin/zypper")).unwrap(); // a Debian or Ubuntu
    stub(&d, "dpkg", "echo amd64");
    stub(&d, "apt-cache", "echo \"${*: -1}:\"; echo '  Installed: (none)'; echo '  Candidate: 4215'");
    Command::new("timeout")
        .args(["20", "python3"])
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/system/pkcon_ask.py"))
        .args(names)
        .env("PATH", d.join("bin"))
        .output()
        .unwrap();
    let answer = read(&d, "answers");
    let _ = std::fs::remove_dir_all(&d);
    answer.trim().to_string()
}

#[test]
fn a_package_for_several_processors_is_taken_for_this_one() {
    for (tool, sep) in [("pkgcli", "_"), ("pkcon", "-")] {
        let list = |rows: &[&str]| {
            let row = |(k, r): (usize, &&str)| format!("{}. {} [x]\\n", k + 1, r.replace('@', sep));
            rows.iter().enumerate().map(row).collect::<String>()
        };
        let ask = |k: u8, names: &[&str], rows: &[&str]| chosen(tool, &format!("{tool}{k}"), names, &list(rows));
        let three = ["sublime-text@3211.i386", "sublime-text@4215.amd64", "sublime-text@4215.arm64"];
        assert_eq!(ask(1, &["install", "sublime-text"], &three), "2", "{tool}");
        // A plan is only read, and a package of another name is never taken.
        assert_eq!(ask(2, &["--plan", "install", "sublime-text"], &three), "none", "{tool}");
        assert_eq!(ask(3, &["install", "sublime"], &three), "none", "{tool}");
        // Two versions: the one apt would take. The same one from two sources: the user decides. None for here: no.
        let versions = ["sublime-text@4200.amd64", "sublime-text@4215.amd64"];
        assert_eq!(ask(4, &["install", "--", "sublime-text"], &versions), "2", "{tool}");
        assert_eq!(ask(5, &["install", "sublime-text"], &["sublime-text@4215.amd64"; 2]), "none", "{tool}");
        let other = ["sublime-text@4215.arm64", "sublime-text@3211.i386"];
        assert_eq!(ask(6, &["install", "sublime-text"], &other), "none", "{tool}");
    }
}

/// Fedora with pkcon, as on 20.12.2026: Penjing's own update waited for ever, because COPR keeps the source package
/// beside the real one and the name fits both.
const FEDORA: &str = r#"
case "$*" in
  *get-updates*)
    echo 'Transaction: Getting updates'; echo 'Results:'
    if [ ! -e $L/done ]; then
      printf 'Available    penjing-tools-9.9-1.fc45.x86_64 (copr:x:avtak:penjing)\n'
      printf 'Available    penjing-0.3.9-2.fc45.x86_64 (copr:x:avtak:penjing)\n'
    fi ;;
  *"update penjing;0.3.9-2.fc45;x86_64;copr:x:avtak:penjing"*) touch $L/done; echo 'Results:' ;;
  *update*) echo 'More than one package matches:' ; printf 'Please choose the correct package: ' ; read -r a; exit 1 ;;
esac
"#;

#[test]
fn an_update_with_pkcon_names_the_exact_package() {
    let d = lab("exact", FEDORA);
    std::fs::rename(d.join("bin/pkgcli"), d.join("bin/pkcon")).unwrap();
    let (v, err) = run(&d, &["update", "penjing"]);
    let v = v.unwrap_or_else(|| panic!("no answer: {err}"));
    assert_eq!(v["updated"], serde_json::json!(["penjing"]), "{v} {err}\n{}", read(&d, "calls"));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn on_fedora_the_question_is_answered_with_this_computers_newest() {
    let arch = std::env::consts::ARCH;
    let ask = |tag: &str, rows: &[String]| {
        let rows: String = rows.iter().enumerate().map(|(k, r)| format!("{}. {r} [code]\\n", k + 1)).collect();
        let body = format!(
            "case \"$*\" in *install*) echo 'More than one package matches:'; printf '{rows}'; \
             printf 'Please choose the correct package: '; a=none; read -r a; echo \"$a\" >> $L/answers ;; esac"
        );
        let d = lab(tag, &body);
        std::fs::rename(d.join("bin/pkgcli"), d.join("bin/pkcon")).unwrap();
        stub(&d, "dpkg", "echo amd64"); // Fedora has it too when alien or apt tools are installed
        // rpm's own comparison, as sort -V sees it.
        stub(
            &d,
            "rpm",
            "set -- $(grep -o '\"[^\"]*\"' <<<\"$2\" | tr -d '\"')\n[ \"$1\" = \"$2\" ] && { echo 0; exit; }\n\
             [ \"$(printf '%s\\n' \"$1\" \"$2\" | sort -V | tail -n1)\" = \"$1\" ] && echo 1 || echo -1",
        );
        Command::new("timeout")
            .args(["20", "python3"])
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/system/pkcon_ask.py"))
            .args(["install", "code"])
            .env("PATH", d.join("bin"))
            .output()
            .unwrap();
        let answer = read(&d, "answers");
        let _ = std::fs::remove_dir_all(&d);
        answer.trim().to_string()
    };
    let row = |v: &str, a: &str| format!("code-{v}.{a}");
    assert_eq!(ask("f1", &[row("1.2-1.el8", "src"), row("1.2-1.el8", arch), row("1.3-1.el8", "armv7hl")]), "2");
    assert_eq!(
        ask("f2", &[row("1.9.1-1", arch), row("1.151.1-1", arch), row("1.20.0-1", arch)]),
        "2",
        "1.151 is newer"
    );
    assert_eq!(ask("f3", &[row("1.2-1", arch), row("1.2-1", arch)]), "", "two sources: the user decides");
}
