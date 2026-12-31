//! The list of all packages and the search in the repositories (plugins/system/packages.py), with a stand-in dnf and rpm
//! on a PATH of their own; and `penjing packages install`, which believes the system's records, not the installer.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn lab(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("penjing-packages-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("bin")).unwrap();
    for t in [
        "bash", "env", "python3", "cat", "grep", "sed", "awk", "tr", "dirname", "timeout", "sort", "cut", "tail",
        "head",
    ] {
        let p = std::env::var("PATH").unwrap().split(':').map(|d| Path::new(d).join(t)).find(|p| p.is_file()).unwrap();
        std::os::unix::fs::symlink(p, d.join("bin").join(t)).unwrap();
    }
    stub(
        &d,
        "dnf5",
        &format!(
            "case \"$*\" in\n\
         *repolist*) printf 'repo id  repo name\\nfedora  Fedora\\nsigned  Signed\\n' ;;\n\
         *--extras*) printf 'gone\\nsigned-app\\nlocal\\n' ;;\n\
         *--installed*) printf '{}' ;;\n\
         *--available*) printf '{}' ;;\nesac",
            "btop\\t1.4-1\\t1000\\tfedora\\tUser\\t1700000000\\tA monitor\\n\
         lib\\t1-1\\t50\\tfedora\\tDependency\\t1700000000\\tUsed by btop\\n\
         kernel\\t7.1-1\\t0\\tfedora\\tUser\\t1\\tThe kernel\\nkernel\\t7.2-1\\t0\\tfedora\\tDependency\\t2\\tThe kernel\\n\
         gone\\t1-1\\t10\\tcopr:x\\tUser\\t3\\tIts source is gone\\n\
         signed-app\\t1-1\\t10\\tsigned\\tUser\\t3\\tdnf cannot read its source as a user\\n\
         local\\t1-1\\t10\\t@commandline\\tExternal User\\t3\\tFrom a file\\n\
         gpg-pubkey\\t1-1\\t0\\t\\tUser\\t3\\tA key\\n",
            "btop\\t1.4-1\\tnoarch\\tfedora\\t500\\tA monitor\\n\
         btop-extra\\t1-1\\tnoarch\\tfedora\\t500\\tMore of it\\n\
         other\\t1-1\\tnoarch\\tfedora\\t500\\tThemes for btop\\n\
         btop-foreign\\t1-1\\tpdp11\\tfedora\\t500\\tFor another processor\\n"
        ),
    );
    // rpm: `installed` marks "new" as installed.
    stub(
        &d,
        "rpm",
        "case \"$*\" in -qa*) printf 'btop\\t1.4-1\\n' ;; '-q -- new') [ -e $L/installed ] ;; *) exit 1 ;; esac",
    );
    d
}

fn stub(lab: &Path, name: &str, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    let f = lab.join("bin").join(name);
    std::fs::write(&f, format!("#!/bin/bash\nL={}\n{body}\n", lab.display())).unwrap();
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn read(lab: &Path, args: &[&str]) -> Output {
    Command::new("python3")
        .arg("-I")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/system/packages.py"))
        .arg("dnf")
        .args(args)
        .env("PATH", lab.join("bin"))
        .env("LPF_DATA", lab.join("lpf"))
        .output()
        .unwrap()
}

fn json(o: &Output) -> serde_json::Value {
    serde_json::from_slice(&o.stdout).unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&o.stderr)))
}

#[test]
fn a_package_built_here_has_a_source() {
    let d = lab("built");
    let local =
        |v: serde_json::Value| v["packages"].as_array().unwrap().iter().find(|p| p["name"] == "local").unwrap().clone();
    let before = local(json(&read(&d, &["list"])));
    assert_eq!((&before["orphan"], &before["source"]), (&true.into(), &"a file".into()));
    std::fs::create_dir_all(d.join("lpf/packages/local")).unwrap();
    let after = local(json(&read(&d, &["list"])));
    assert_eq!((&after["orphan"], &after["source"]), (&false.into(), &"this computer".into()));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn every_package_once_with_who_chose_it_and_whether_it_has_a_source() {
    let d = lab("list");
    let v = json(&read(&d, &["list"]));
    let row = |n: &str| v["packages"].as_array().unwrap().iter().find(|p| p["name"] == n).unwrap().clone();
    assert_eq!(v["packages"].as_array().unwrap().len(), 6, "no key, and the kernel once: {v}");
    assert_eq!((row("btop")["chosen"].clone(), row("lib")["chosen"].clone()), (true.into(), false.into()));
    assert_eq!((row("kernel")["version"].clone(), row("kernel")["also"].clone()), ("7.2-1".into(), 1.into()));
    assert_eq!(row("gone")["orphan"], true);
    assert_eq!(row("signed-app")["orphan"], false, "its source is on");
    assert_eq!((row("local")["orphan"].clone(), row("local")["source"].clone()), (true.into(), "a file".into()));
    // A list that cannot be read is an error, never an empty system.
    stub(&d, "dnf5", "echo 'cannot open the database' >&2; exit 1");
    let o = read(&d, &["list"]);
    assert!(!o.status.success() && String::from_utf8_lossy(&o.stderr).contains("cannot open the database"));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_search_puts_the_name_first_and_leaves_other_processors_out() {
    let d = lab("search");
    let v = json(&read(&d, &["search", "btop"]));
    let names: Vec<&str> = v["found"].as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["btop", "btop-extra", "other"]);
    assert_eq!((v["found"][0]["have"].clone(), v["found"][1]["have"].is_null()), ("1.4-1".into(), true));
    for bad in ["", "a", "-", "--", "* ?"] {
        assert!(!read(&d, &["search", bad]).status.success(), "{bad:?}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_install_counts_only_when_the_system_has_the_package() {
    let d = lab("install");
    let plugins = d.join("plugins/system");
    std::fs::create_dir_all(&plugins).unwrap();
    std::fs::write(
        plugins.join("plugin.toml"),
        "contract = 1\nid = \"system\"\nname = \"System packages\"\nkind = \"packages\"\nexec = \"p.sh\"\norder = 1\nneeds = []\nsubcommands = [\"restore\"]\n",
    )
    .unwrap();
    let says = |body: &str| {
        stub(&d, "p", body);
        let _ = std::fs::remove_file(plugins.join("p.sh"));
        std::fs::rename(d.join("bin/p"), plugins.join("p.sh")).unwrap();
    };
    let install = |name: &str, caller: &str| {
        Command::new(env!("CARGO_BIN_EXE_penjing"))
            .args(["packages", "install", name, "-y"])
            .env("PATH", d.join("bin"))
            .env("HOME", &d)
            .env("XDG_STATE_HOME", d.join("state"))
            .env("XDG_CONFIG_HOME", d.join("config"))
            .env("PENJING_PLUGIN_PATH", d.join("plugins"))
            .env("PENJING_CALLER", caller)
            .output()
            .unwrap()
    };
    let err = |o: &Output| String::from_utf8_lossy(&o.stderr).into_owned();
    says("echo \"$*\" >> $L/calls; echo '{\"installed\":[\"new\"],\"failed\":[]}'");
    let o = install("new", "");
    assert!(!o.status.success() && err(&o).contains("new is not installed"), "it only said so: {}", err(&o));
    says(
        "echo \"$*\" >> $L/calls; echo '{\"installed\":[],\"failed\":[{\"id\":\"new\",\"error\":\"it would remove chrony\"}]}'",
    );
    let o = install("new", "");
    assert!(err(&o).contains("it would remove chrony"), "{} {}", err(&o), String::from_utf8_lossy(&o.stdout));
    says("echo \"$*\" >> $L/calls; : > $L/installed; echo '{\"installed\":[\"new\"],\"failed\":[]}'");
    let o = install("new", "");
    assert!(o.status.success(), "{}", err(&o));
    let calls = std::fs::read_to_string(d.join("calls")).unwrap();
    // Neither a pattern, nor an option, nor an agent gets as far as the plugin.
    assert!(!install("n*", "").status.success() && !install("new", "agent").status.success());
    assert_eq!(std::fs::read_to_string(d.join("calls")).unwrap(), calls);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn zyppers_nothing_found_is_an_answer_and_its_error_is_an_error() {
    let d = lab("zypper");
    let search = |body: &str| {
        stub(&d, "zypper", body);
        Command::new("python3")
            .arg("-I")
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/system/packages.py"))
            .args(["zypper", "search", "sl"])
            .env("PATH", d.join("bin"))
            .output()
            .unwrap()
    };
    let v = json(&search(
        "printf 'S | Name | Summary | Type\\n--+--+--+--\\n  | sl | A train | package\\ni+ | btop-sl | x | package\\n'",
    ));
    assert_eq!((v["found"][0]["name"].clone(), v["found"][1]["name"].clone()), ("sl".into(), "btop-sl".into()), "{v}");
    assert_eq!(json(&search("echo 'No matching items found.'; exit 104"))["found"], serde_json::json!([]));
    let o = search("echo 'Unknown option --nothing' >&2; exit 2");
    assert!(!o.status.success() && String::from_utf8_lossy(&o.stderr).contains("Unknown option"));
    let _ = std::fs::remove_dir_all(&d);
}
