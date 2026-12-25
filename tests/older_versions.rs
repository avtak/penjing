//! Going back to an older version of a system package: what the package manager would change is read whole or refused, only
//! the packages shown may go back, the system's own records decide what did, and "Update all" leaves the newer version
//! alone until the next one. Stand-in tools on a PATH of their own; nothing is installed.

use std::path::{Path, PathBuf};
use std::process::Command;

fn lab(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("penjing-older-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("bin")).unwrap();
    for t in [
        "bash", "env", "python3", "cat", "grep", "sed", "awk", "tr", "dirname", "timeout", "sort", "cut", "tail",
        "head", "touch", "sleep", "rm",
    ] {
        let p = std::env::var("PATH").unwrap().split(':').map(|d| Path::new(d).join(t)).find(|p| p.is_file()).unwrap();
        std::os::unix::fs::symlink(p, d.join("bin").join(t)).unwrap();
    }
    d
}

fn stub(lab: &Path, name: &str, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    let f = lab.join("bin").join(name);
    std::fs::write(&f, format!("#!/bin/bash\nL={}\n{body}\n", lab.display())).unwrap();
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn system_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/system")
}

/// A Python line with the plugin's modules at hand; `text` is its stdin.
fn python(lab: &Path, code: &str, text: &str) -> String {
    use std::io::Write;
    let mut c = Command::new("python3")
        .args([
            "-B",
            "-c",
            &format!("import json, sys; sys.path.insert(0, sys.argv[1]); text = sys.stdin.read()\n{code}"),
        ])
        .arg(system_dir())
        .env("PATH", lab.join("bin"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    c.stdin.take().unwrap().write_all(text.as_bytes()).unwrap();
    String::from_utf8_lossy(&c.wait_with_output().unwrap().stdout).trim().to_string()
}

fn plugin(lab: &Path, args: &[&str]) -> (Option<serde_json::Value>, String) {
    let o = Command::new("bash")
        .arg(system_dir().join("system.sh"))
        .args(args)
        .env("PATH", lab.join("bin"))
        .env("HOME", lab)
        .env("XDG_STATE_HOME", lab.join("state"))
        .env("PENJING_NO_PROMPT", "1")
        .output()
        .unwrap();
    (serde_json::from_slice(&o.stdout).ok(), String::from_utf8_lossy(&o.stderr).into_owned())
}

const LOADING: &str =
    "Updating and loading repositories:\n Fedora 45   100% | 1 KiB/s | 1 KiB | 00m00s\nRepositories loaded.\n";
const HEAD: &str = "Package        Arch   Version         Repository  Size\n";
const GIT: &str = "Downgrading:\n git           x86_64 0:2.55.0-2.fc45 fedora      57.7 KiB\n   replacing git x86_64 0:2.98.0-1.fc45 updates 58.0 KiB\n \
                   git-core      x86_64 0:2.55.0-2.fc45 fedora      25.5 MiB\n   replacing git-core x86_64 0:2.98.0-1.fc45 updates 28.8 MiB\n";
const END: &str = "\nTransaction Summary:\n Replacing:          2 packages\n Downgrading:        2 packages\n\nOperation aborted by the user.\n";

#[test]
fn dnfs_plan_is_read_whole_or_refused() {
    let d = lab("dnf");
    let read = |t: &str| python(&d, "import older; print(json.dumps(older.read_dnf(text)))", t);
    let v: serde_json::Value = serde_json::from_str(&read(&format!("{LOADING}\n{HEAD}{GIT}{END}"))).unwrap();
    assert!(v[1].is_null(), "{v}");
    assert_eq!(v[0].as_array().unwrap().len(), 2);
    assert_eq!((v[0][1]["name"].clone(), v[0][1]["from"].clone()), ("git-core".into(), "2.98.0-1.fc45".into()));
    assert_eq!((v[0][1]["to"].clone(), v[0][1]["source"].clone()), ("2.55.0-2.fc45".into(), "fedora".into()));
    // Anything beside going back is not done: a removal, an install, an update.
    for (section, word) in [
        ("Removing dependent packages:", "removing dependent packages"),
        ("Installing dependencies:", "installing dependencies"),
        ("Upgrading:", "upgrading"),
    ] {
        let more = format!("{LOADING}\n{HEAD}{GIT}{section}\n foo x86_64 0:1-1 fedora 1 KiB\n{END}");
        let v: serde_json::Value = serde_json::from_str(&read(&more)).unwrap();
        assert_eq!(v[1], format!("it would also change foo ({word})"));
        assert_eq!(v[0], serde_json::json!([]));
    }
    // One that would replace another package, and an answer without a table.
    let other = GIT.replace("replacing git-core", "replacing git-old");
    assert!(read(&format!("{LOADING}\n{HEAD}{other}{END}")).contains("it would also replace git-old"));
    assert!(
        read(&format!("{LOADING}Failed to resolve the transaction:\nProblem: x\n  - package a needs b\n"))
            .contains("package a needs b")
    );
    assert!(read(LOADING).contains("no plan for it"));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn apts_plan_is_read_whole_or_refused() {
    let d = lab("apt");
    stub(&d, "dpkg", "[ \"$2\" = 1.0 ] && [ \"$4\" = 2.0 ]"); // --compare-versions A lt B
    let read = |t: &str| python(&d, "import older; print(json.dumps(older.read_apt(text, '')))", t);
    let v = read("Inst foo [2.0] (1.0 Ubuntu:24.04/noble [amd64])\nConf foo (1.0 Ubuntu:24.04/noble [amd64])\n");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&v).unwrap(),
        serde_json::json!([[{"name": "foo", "arch": "amd64", "from": "2.0", "to": "1.0", "source": "Ubuntu:24.04/noble"}], null])
    );
    assert!(read("Remv bar [1]\nInst foo [2.0] (1.0 U [amd64])\n").contains("it would remove bar"));
    assert!(read("Inst new (1.0 U [amd64])\n").contains("it would also install new"));
    assert!(read("Inst up [1.0] (2.0 U [amd64])\n").contains("it would also update up"));
    assert!(
        read("The following packages have unmet dependencies:\n git : Depends: git-man (< 1:2.43.0-.) but 1:2.50 is to be installed\n")
            .contains("git would not fit any more (depends git-man (< 1:2.43.0-.))")
    );
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn packagekit_may_put_back_only_what_was_shown() {
    let d = lab("guard");
    let may = |plan: &str| {
        python(&d, "import pkcon_ask as p; print(p.only_downgrades(text.encode(), {'git', 'git-core'}))", plan)
    };
    let down = "The following packages have to be downgraded:\n git-core_2.55.0-2.fc45.x86_64\tGit\n";
    assert_eq!(may(&format!("{down}Proceed with changes? [N/y] ")), "True");
    for more in [
        " glibc_2.42-1.fc45.x86_64\tlibc\n",
        "The following packages have to be removed:\n foo_1-1.fc45.x86_64\tfoo\n",
        "The following packages have to be installed:\n foo_1-1.fc45.x86_64\tfoo\n",
        " a line that hides something\n",
    ] {
        assert_eq!(may(&format!("{down}{more}")), "False", "{more}");
    }
    assert_eq!(may("The following packages have to be updated:\n git_3-1.fc45.x86_64\tGit\n"), "False");
    let _ = std::fs::remove_dir_all(&d);
}

/// Fedora with git and curl; `version` holds git's installed version, and a newer git and curl wait.
fn fedora(tag: &str) -> PathBuf {
    let d = lab(tag);
    std::fs::write(d.join("version"), "2.98.0-1.fc45").unwrap();
    std::fs::write(d.join("plan"), format!("{LOADING}\n{HEAD}{GIT}{END}")).unwrap();
    stub(
        &d,
        "dnf5",
        "case \"$*\" in --version) echo 5 ;; *downgrade*) cat $L/plan; exit 1 ;; *repoquery*--available*) printf 'git\\t2.55.0-2.fc45\\tx86_64\\tfedora\\ngit\\t2.98.0-1.fc45\\tx86_64\\tupdates\\n' ;; *) exit 0 ;; esac",
    );
    stub(
        &d,
        "rpm",
        "v=$(cat $L/version)\ncase \"$*\" in\n  *lua*) printf '2.98.0-1.fc45\\n2.55.0-2.fc45\\n' ;;\n  *arch*' git'|*arch*' git-core') printf '%s\\tx86_64\\n' \"$v\" ;;\n  *' git') echo \"$v\" ;;\n  *' curl') echo 8-1 ;;\n  *) exit 1 ;;\nesac",
    );
    d
}

#[test]
fn it_goes_back_and_update_all_leaves_it_alone_until_a_newer_one_is_out() {
    let d = fedora("back");
    // PackageKit says it did it, and nothing changed: nothing went back, nothing is noted.
    stub(&d, "pkcon", "echo \"$*\" >> $L/calls");
    let (v, err) = plugin(&d, &["go-older", "git", "2.55.0-2.fc45"]);
    assert_eq!(v.unwrap_or_else(|| panic!("{err}"))["back"], serde_json::json!([]));
    assert!(!d.join("state/penjing/system-left.json").exists());
    stub(&d, "pkcon", "echo \"$*\" >> $L/calls; printf 2.55.0-2.fc45 > $L/version");
    let (v, err) = plugin(&d, &["go-older", "git", "2.55.0-2.fc45"]);
    let v = v.unwrap_or_else(|| panic!("{err}"));
    assert_eq!((v["back"].as_array().unwrap().len(), v["failed"].clone()), (2, serde_json::json!([])), "{v}");
    let calls = std::fs::read_to_string(d.join("calls")).unwrap();
    assert!(
        calls.ends_with(
            "-p install --allow-downgrade git;2.55.0-2.fc45;x86_64;fedora git-core;2.55.0-2.fc45;x86_64;fedora\n"
        ),
        "{calls}"
    );

    // Both wait again. The check marks git, and an update of everything names curl only.
    let waiting = |git: &str| {
        format!(
            "case \"$*\" in *get-updates*) printf 'Results:\\nNormal\\tgit-{git}.x86_64 (updates)\\n'; [ -e $L/done ] || printf 'Normal\\tcurl-9-1.x86_64 (updates)\\n' ;; *) echo \"$*\" >> $L/calls; touch $L/done ;; esac"
        )
    };
    stub(&d, "pkcon", &waiting("2.98.0-1.fc45"));
    let _ = std::fs::remove_file(d.join("calls"));
    let (v, err) = plugin(&d, &["check"]);
    let v = v.unwrap_or_else(|| panic!("{err}"));
    assert_eq!((v["updates"][0]["left"].clone(), v["updates"][0]["unsure"].clone()), (true.into(), true.into()), "{v}");
    assert!(v["updates"][1]["left"].is_null(), "{v}");
    let (v, err) = plugin(&d, &["update"]);
    let v = v.unwrap_or_else(|| panic!("{err}"));
    assert_eq!(v["updated"], serde_json::json!(["curl"]), "{v} {err}");
    assert_eq!(std::fs::read_to_string(d.join("calls")).unwrap(), "-p update curl;9-1;x86_64;updates\n");
    assert_eq!(v["notes"].as_array().unwrap().len(), 0, "{v}");

    // A newer one is offered as always.
    stub(&d, "pkcon", &waiting("2.99.0-1.fc45"));
    assert!(plugin(&d, &["check"]).0.unwrap()["updates"][0]["left"].is_null());

    // Another update brought the newer git along: said, and forgotten.
    let _ = std::fs::remove_file(d.join("done"));
    stub(
        &d,
        "pkcon",
        &waiting("2.98.0-1.fc45").replace("touch $L/done", "touch $L/done; printf 2.98.0-1.fc45 > $L/version"),
    );
    let v = plugin(&d, &["update"]).0.unwrap();
    assert!(v["notes"].to_string().contains("git is on its newer version again"), "{v}");
    assert_eq!(std::fs::read_to_string(d.join("state/penjing/system-left.json")).unwrap(), "{}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_plan_that_does_more_never_reaches_packagekit() {
    let d = fedora("more");
    stub(&d, "pkcon", "echo \"$*\" >> $L/calls");
    std::fs::write(d.join("plan"), format!("{LOADING}\n{HEAD}{GIT}Removing:\n foo x86_64 0:1-1 fedora 1 KiB\n{END}"))
        .unwrap();
    let (v, err) = plugin(&d, &["go-older", "git", "2.55.0-2.fc45"]);
    assert!(v.is_none() && err.contains("it would also change foo"), "{err}");
    // Nor does a version no source has, or a name that is an option.
    for args in [["go-older", "git", "1.0-1"], ["go-older", "-y", "1.0-1"], ["older", "--help", ""]] {
        assert!(plugin(&d, &args).0.is_none(), "{args:?}");
    }
    assert!(!d.join("calls").exists());
    let _ = std::fs::remove_dir_all(&d);
}
