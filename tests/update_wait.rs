//! The waiting period (plugins/update-wait): new versions of uv tools and npm, pnpm and Bun global packages are
//! installed only once they are old enough. Stand-in tools on a throwaway home write down what they were asked;
//! nothing is installed and the network is not used.

use std::path::{Path, PathBuf};
use std::process::Command;

fn plugins() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins")
}

fn home(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("penjing-wait-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("bin")).unwrap();
    d
}

/// Runs `cmd` with only the stand-ins and the system's basic tools on PATH (a real npm, pnpm or uv is not found).
fn run(home: &Path, cmd: &str, wait: Option<&str>) -> (bool, String, String) {
    let tools = home.join("tools");
    std::fs::create_dir_all(&tools).unwrap();
    for t in ["bash", "sh", "env", "python3", "cat", "grep", "cut", "dirname", "readlink", "mktemp", "rm", "printf"] {
        if let Ok(p) = which(t) {
            let _ = std::os::unix::fs::symlink(p, tools.join(t));
        }
    }
    let mut c = Command::new("bash");
    c.args(["-c", cmd])
        .env("HOME", home)
        .env("PATH", format!("{}:{}", home.join("bin").display(), tools.display()))
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("PENJING_WAIT_DAYS");
    if let Some(w) = wait {
        c.env("PENJING_WAIT_DAYS", w);
    }
    let o = c.output().unwrap();
    (o.status.success(), String::from_utf8_lossy(&o.stdout).into(), String::from_utf8_lossy(&o.stderr).into())
}

fn which(t: &str) -> Result<PathBuf, ()> {
    std::env::var("PATH").unwrap_or_default().split(':').map(|d| Path::new(d).join(t)).find(|p| p.is_file()).ok_or(())
}

fn stub(home: &Path, name: &str, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    let f = home.join("bin").join(name);
    std::fs::write(&f, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn days_ago(d: u64) -> String {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() - d * 86_400;
    let o = Command::new("date").args(["-u", "-d", &format!("@{t}"), "+%Y-%m-%dT%H:%M:%S.000Z"]).output().unwrap();
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

/// npm with one global package, cowsay 1.0.0; 1.1.0 is five days old, 1.2.0 (latest) one day old.
fn npm_stub(home: &Path) {
    let times = format!(
        r#"{{"created":"2020-01-01T00:00:00.000Z","1.0.0":"2020-01-01T00:00:00.000Z","1.1.0":"{}","1.2.0":"{}","1.3.0-beta.1":"{}"}}"#,
        days_ago(5),
        days_ago(1),
        days_ago(9)
    );
    let log = home.join("npm.log");
    stub(
        home,
        "npm",
        &format!(
            "echo \"$*\" >> {log}\ncase \"$*\" in\n  'outdated -g --json') echo '{{\"cowsay\":{{\"current\":\"1.0.0\",\"latest\":\"1.2.0\"}}}}'; exit 1 ;;\n  'view cowsay time --json') echo '{times}' ;;\n  'ls -g --depth=0 --json') echo '{{\"dependencies\":{{\"cowsay\":{{\"version\":\"1.0.0\"}}}}}}' ;;\n  'prefix -g') echo {h} ;;\nesac",
            log = log.display(),
            h = home.display()
        ),
    );
}

#[test]
fn the_setting_reads_three_days_by_default_and_writes_what_is_chosen() {
    let h = home("setting");
    let py = plugins().join("update-wait/update_wait.py");
    let (ok, out, _) = run(&h, &format!("python3 {} status", py.display()), None);
    assert!(ok);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["settings"][0]["value"], "3 days", "{out}");
    assert!(run(&h, &format!("python3 {} set wait Off", py.display()), None).0);
    assert_eq!(std::fs::read_to_string(h.join(".config/penjing/update-wait")).unwrap().trim(), "0");
    let (_, out, _) = run(&h, &format!("python3 {} status", py.display()), None);
    assert!(out.contains("\"value\": \"Off\""), "{out}");
    let (ok, _, err) = run(&h, &format!("python3 {} set wait forever", py.display()), None);
    assert!(!ok && err.contains("not a waiting period"), "{err}");
}

/// npm lists a version as outdated when it is only another one than the registry's "latest": also a newer one.
#[test]
fn an_installed_version_ahead_of_the_latest_is_not_an_update() {
    let h = home("ahead");
    for (have, offered) in [("1.3.0", false), ("2.0.0-beta.1", false), ("1.2.0-beta.4", true)] {
        let old = days_ago(9);
        stub(
            &h,
            "npm",
            &format!(
                r#"case "$*" in
  'outdated -g --json') echo '{{"cowsay":{{"current":"{have}","latest":"1.2.0"}}}}'; exit 1 ;;
  'view cowsay time --json') echo '{{"1.2.0":"{old}"}}' ;;
esac"#
            ),
        );
        for wait in ["3", "0"] {
            let cmd = format!("python3 {} check", plugins().join("npm/npm.py").display());
            let (_, out, err) = run(&h, &cmd, Some(wait));
            assert_eq!(out.contains("\"available\": \"1.2.0\""), offered, "{have}, waiting {wait}: {out}{err}");
            assert!(!err.contains("is newer than"), "{have}: {err}");
        }
    }
    let _ = std::fs::remove_dir_all(&h);
}

/// A pre-release is never taken back to an older stable version, nor a stable one to its pre-release.
#[test]
fn a_version_never_goes_down() {
    let h = home("down");
    let code = "import sys; sys.path.insert(0, sys.argv[1]); import common_dev as c\n\
                t = {'1.1.0': '2026-01-01T00:00:00Z', '1.2.0': '2099-01-01T00:00:00Z', '1.2.1-rc.1': '2026-01-01T00:00:00Z'}\n\
                assert c.aged_version(t, '1.2.0-beta.4', '1.2.0', 3) is None\n\
                assert c.aged_version(t, '1.0.0', '1.2.0', 3) == '1.1.0'\n\
                assert c.aged_version(t, 'strange', '1.2.0', 3) is None\n\
                assert c.wait_pending({'x': ('1.2.0', '1.2.0-rc.1')}, 0) == {}\n\
                assert c.wait_pending({'x': ('1.2.0-rc.1', '1.2.0')}, 0) == {'x': ('1.2.0-rc.1', '1.2.0')}\n\
                assert c.wait_pending({'x': ('1.2.0+build.5', '1.2.0')}, 0) == {'x': ('1.2.0+build.5', '1.2.0')}\n";
    let (ok, _, err) = run(&h, &format!("python3 -c \"{code}\" {}", plugins().display()), None);
    assert!(ok, "{err}");
    let _ = std::fs::remove_dir_all(&h);
}

#[test]
fn npm_offers_the_newest_version_old_enough_and_installs_it_with_its_dependencies_waiting() {
    let h = home("npm");
    npm_stub(&h);
    let npm = plugins().join("npm/npm.py");
    let (ok, out, _) = run(&h, &format!("python3 {} check", npm.display()), Some("3"));
    assert!(ok, "{out}");
    assert!(out.contains("\"available\": \"1.1.0\""), "1.2.0 is a day old, 1.1.0 five: {out}");
    run(&h, &format!("python3 {} update cowsay", npm.display()), Some("3"));
    let log = std::fs::read_to_string(h.join("npm.log")).unwrap();
    assert!(log.contains("install -g --min-release-age=3 cowsay@1.1.0"), "{log}");
    // A week: nothing is old enough, so nothing is offered.
    let (_, out, err) = run(&h, &format!("python3 {} check", npm.display()), Some("7"));
    assert!(out.contains("\"updates\": []"), "{out}");
    assert!(err.contains("offered once it is that old"), "{err}");
    // Off: the latest, at once, without the flag.
    let (_, out, _) = run(&h, &format!("python3 {} check", npm.display()), Some("0"));
    assert!(out.contains("\"available\": \"1.2.0\""), "{out}");
}

#[test]
fn pnpm_finds_its_bin_folder_and_waits_like_npm() {
    let h = home("pnpm");
    npm_stub(&h); // the publish times come from `npm view`
    let log = h.join("pnpm.log");
    stub(
        &h,
        "pnpm",
        &format!(
            "echo \"$*\" >> {log}\ncase \"$*\" in\n  'bin -g') echo 'ERROR The configured global bin directory \"{h}/pnpmbin\" is not in PATH' >&2; exit 1 ;;\n  'ls -g --depth 0 --json') echo '[{{\"dependencies\":{{\"cowsay\":{{\"version\":\"1.0.0\"}}}}}}]' ;;\n  'outdated -g --format json') echo '{{\"cowsay\":{{\"current\":\"1.0.0\",\"latest\":\"1.2.0\"}}}}'; exit 1 ;;\n  *) case \"$PATH\" in {h}/pnpmbin:*) ;; *) echo 'not on PATH' >&2; exit 1 ;; esac ;;\nesac",
            log = log.display(),
            h = h.display()
        ),
    );
    let p = plugins().join("pnpm/pnpm.py");
    let (ok, out, err) = run(&h, &format!("python3 {} check", p.display()), Some("3"));
    assert!(ok, "{out} {err}");
    assert!(out.contains("\"available\": \"1.1.0\""), "{out}");
    run(&h, &format!("python3 {} update cowsay", p.display()), Some("3"));
    let log = std::fs::read_to_string(&log).unwrap();
    assert!(log.contains("add -g --config.minimum-release-age=4320 cowsay@1.1.0"), "{log}");
}

#[test]
fn uv_checks_and_upgrades_with_exclude_newer() {
    let h = home("uv");
    let tool = h.join("uvtools/httpie");
    std::fs::create_dir_all(tool.join("bin")).unwrap();
    std::fs::write(tool.join("uv-receipt.toml"), "[tool]\nrequirements = [{ name = \"httpie\" }]\n").unwrap();
    std::fs::write(tool.join("bin/python"), "").unwrap();
    let log = h.join("uv.log");
    stub(
        &h,
        "uv",
        &format!(
            "printf '%s|' \"$@\" >> {log}; echo >> {log}\ncase \"$1 $2\" in\n  'tool dir') echo {t} ;;\n  'tool list') echo 'httpie v3.0.0' ;;\nesac",
            log = log.display(),
            t = h.join("uvtools").display()
        ),
    );
    let uv = plugins().join("uv/uv.sh");
    assert!(run(&h, &format!("bash {} check", uv.display()), Some("3")).0);
    assert!(run(&h, &format!("bash {} update httpie", uv.display()), Some("3")).0);
    let l = std::fs::read_to_string(&log).unwrap();
    assert!(l.contains("pip|install|--dry-run|") && l.contains("|--exclude-newer|3 days|"), "{l}");
    assert!(l.contains("tool|upgrade|--exclude-newer|3 days|httpie|"), "{l}");
    // Off, on a tool whose receipt holds Penjing's duration: the duration is cleared.
    std::fs::write(tool.join("uv-receipt.toml"), "[tool]\nrequirements = [{ name = \"httpie\" }]\n\n[tool.options]\nexclude-newer = \"2026-01-01T00:00:00Z\"\nexclude-newer-span = \"P3D\"\n").unwrap();
    std::fs::write(&log, "").unwrap();
    assert!(run(&h, &format!("bash {} check", uv.display()), Some("0")).0);
    assert!(run(&h, &format!("bash {} update httpie", uv.display()), Some("0")).0);
    let l = std::fs::read_to_string(&log).unwrap();
    assert!(
        !l.contains("pip|install|--dry-run|-p") || !l.contains("--exclude-newer|2026"),
        "the old duration is not used in the check: {l}"
    );
    assert!(l.contains("tool|upgrade|--exclude-newer|false|httpie|"), "{l}");
}

#[test]
fn without_a_connection_a_source_says_so_and_claims_no_update() {
    let h = home("offline");
    // npm's own answer without a network: exit 1 and an error object.
    stub(
        &h,
        "npm",
        "echo '{\"error\":{\"code\":\"ENOTFOUND\",\"summary\":\"request to the registry failed\"}}'; exit 1",
    );
    let (ok, _, err) = run(&h, &format!("python3 {} check", plugins().join("npm/npm.py").display()), Some("3"));
    assert!(!ok && err.contains("npm could not look"), "{err}");
    // cargo: the index cannot be read.
    stub(&h, "cargo", "echo 'ripgrep v14.0.0:'");
    stub(&h, "curl", "exit 6");
    let cargo = plugins().join("cargo/cargo.py");
    let (ok, out, _) = run(&h, &format!("python3 {} check", cargo.display()), Some("3"));
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert!(ok && v["updates"] == serde_json::json!([]) && v["errors"][0]["id"] == "ripgrep", "{out}");
}
