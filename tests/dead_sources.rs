//! Package sources that are gone (plugins/system/dead_sources.py): a repository is named only after three days of "not
//! found", or at once by COPR's own word; a slow or closed server never is. A stand-in dnf on a PATH of its own and a
//! small web server on this machine; nothing is asked on the internet and nothing is changed.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Answers /ok/... with 200, /gone/... with 404, /closed/... with 403, /broken/... with 500.
fn server() -> u16 {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut c in l.incoming().flatten() {
            let mut buf = [0u8; 2048];
            let n = c.read(&mut buf).unwrap_or(0);
            let line = String::from_utf8_lossy(&buf[..n]).lines().next().unwrap_or("").to_string();
            let code = match line {
                l if l.contains("/gone/") => "404 Not Found",
                l if l.contains("/closed/") => "403 Forbidden",
                l if l.contains("/broken/") => "500 Error",
                _ => "200 OK",
            };
            let _ = write!(c, "HTTP/1.0 {code}\r\nContent-Length: 0\r\n\r\n");
        }
    });
    port
}

fn lab(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("penjing-gone-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("bin")).unwrap();
    std::fs::create_dir_all(d.join("penjing")).unwrap();
    for t in ["bash", "env", "python3", "cat", "grep", "sed", "awk", "tr", "dirname", "timeout", "touch", "rm"] {
        let p = std::env::var("PATH").unwrap().split(':').map(|d| Path::new(d).join(t)).find(|p| p.is_file()).unwrap();
        std::os::unix::fs::symlink(p, d.join("bin").join(t)).unwrap();
    }
    stub(&d, "rpm", "case \"$*\" in *own.repo*) printf fedora-repos ;; *) exit 1 ;; esac");
    d
}

fn stub(lab: &Path, name: &str, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    let f = lab.join("bin").join(name);
    std::fs::write(&f, format!("#!/bin/bash\nL={}\n{body}\n", lab.display())).unwrap();
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// dnf5 with these repositories (id, address); `scrcpy` came from the one called "gone".
fn dnf(lab: &Path, repos: &[(&str, String)]) {
    let rows: Vec<serde_json::Value> = repos
        .iter()
        .map(|(id, url)| {
            serde_json::json!({"id": id, "name": format!("The {id} one"), "is_enabled": true, "base_url": [url],
                               "metalink": "", "mirrorlist": "", "repo_file_path": format!("/etc/yum.repos.d/{id}.repo")})
        })
        .collect();
    std::fs::write(lab.join("repos"), serde_json::to_string(&rows).unwrap()).unwrap();
    stub(
        lab,
        "dnf5",
        "case \"$*\" in\n  --version) echo 5 ;;\n  *'repo info'*) cat $L/repos ;;\n  *repoquery*) printf 'scrcpy|gone\\nbash|own\\n' ;;\n\
         *'repo list --all'*) echo '[{\"id\":\"gone\"},{\"id\":\"ok\"}]' ;;\n\
         *'repo list --enabled'*) [ -e $L/off ] && echo '[{\"id\":\"ok\"}]' || echo '[{\"id\":\"gone\"},{\"id\":\"ok\"}]' ;;\nesac",
    );
}

fn dead(lab: &Path) -> Vec<serde_json::Value> {
    let o = Command::new("python3")
        .arg("-I")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/system/dead_sources.py"))
        .arg("dnf")
        .env("PATH", lab.join("bin"))
        .env("XDG_STATE_HOME", lab)
        .env_remove("http_proxy")
        .output()
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert!(o.status.success() && o.stderr.is_empty(), "{}", String::from_utf8_lossy(&o.stderr));
    v["sources"].as_array().unwrap().clone()
}

/// Every "first not there" in the state file, moved `days` back.
fn earlier(lab: &Path, days: u64) {
    let f = lab.join("penjing/sources.json");
    let mut v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
    for s in v.as_object_mut().unwrap().values_mut() {
        for k in ["since", "ok"] {
            if let Some(t) = s[k].as_u64() {
                s[k] = (t - days * 86400).into();
            }
        }
    }
    std::fs::write(&f, v.to_string()).unwrap();
}

#[test]
fn a_source_is_gone_after_three_days_of_not_found_and_never_for_another_reason() {
    let (d, p) = (lab("days"), server());
    let at = |what: &str| format!("http://127.0.0.1:{p}/{what}/");
    let repos = ["ok", "gone", "closed", "broken", "own"].map(|n| (n, at(if n == "own" { "gone" } else { n })));
    dnf(&d, &repos);
    assert!(dead(&d).is_empty(), "the first day says nothing");
    earlier(&d, 2);
    assert!(dead(&d).is_empty(), "nor do two");
    earlier(&d, 2);
    let got = dead(&d);
    assert_eq!(got.len(), 1, "only the one not found; the distribution's own is left out: {got:?}");
    assert_eq!(got[0]["id"], "gone");
    assert_eq!(got[0]["packages"], serde_json::json!(["scrcpy"]));
    assert_eq!(got[0]["off"], true);
    // It answers again: forgotten, and the count begins anew.
    dnf(&d, &[("gone", at("ok"))]);
    assert!(dead(&d).is_empty());
    dnf(&d, &[("gone", at("gone"))]);
    assert!(dead(&d).is_empty());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn without_a_network_no_source_is_gone() {
    let d = lab("offline");
    // No server of that name, and nothing else that answers: that is the network, not the source.
    dnf(&d, &[("gone", "https://nothing.invalid/a/".into()), ("other", "https://nothing.invalid/b/".into())]);
    for _ in 0..2 {
        assert!(dead(&d).is_empty());
        if d.join("penjing/sources.json").exists() {
            earlier(&d, 9);
        }
    }
    // An address with a password or a token in it is not asked: without them its "no" says nothing.
    dnf(&d, &[("gone", "http://me:secret@127.0.0.1:1/gone/".into())]);
    assert!(dead(&d).is_empty());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_source_is_switched_off_only_when_dnf_says_so_afterwards() {
    let d = lab("off");
    dnf(&d, &[]);
    let run = |id: &str| {
        Command::new("bash")
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/system/system.sh"))
            .args(["source-off", id])
            .env("PATH", d.join("bin"))
            .env("HOME", &d)
            .output()
            .unwrap()
    };
    // The password dialog was closed: pkcon ends without an error, and nothing changed.
    stub(&d, "pkcon", "echo \"$*\" >> $L/calls");
    let o = run("gone");
    assert!(!o.status.success() && String::from_utf8_lossy(&o.stderr).contains("nothing changed"));
    stub(&d, "pkcon", "echo \"$*\" >> $L/calls; touch $L/off");
    let o = run("gone");
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(std::fs::read_to_string(d.join("calls")).unwrap(), "-p repo-disable gone\n-p repo-disable gone\n");
    // An id dnf does not know never reaches PackageKit.
    assert!(!run("nobody").status.success() && !run("-y").status.success());
    assert_eq!(std::fs::read_to_string(d.join("calls")).unwrap().lines().count(), 2);
    let _ = std::fs::remove_dir_all(&d);
}

/// The plugin's own functions, with a Python line that prints what is asked.
fn python(lab: &Path, code: &str, args: &[&str]) -> String {
    let o = Command::new("python3")
        .args([
            "-B",
            "-c",
            &format!("import json, sys; sys.path.insert(0, sys.argv[1]); import dead_sources as d\n{code}"),
        ])
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/system"))
        .args(args)
        .env("PATH", lab.join("bin"))
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

#[test]
fn copr_and_launchpad_say_themselves_that_a_project_does_not_exist() {
    let (d, p) = (lab("hosts"), server());
    let word = |api: &str, url: &str| {
        let base = format!("http://127.0.0.1:{p}/{api}/x");
        python(&d, "d.COPR_API = d.PPA_API = sys.argv[2]; print(d.host_has_none(sys.argv[3]))", &[&base, url])
    };
    let copr = "https://download.copr.fedorainfracloud.org/results/zeno/scrcpy/fedora-45-x86_64/";
    let ppa = "https://ppa.launchpadcontent.net/someone/thing/ubuntu";
    assert_eq!(word("gone", copr), "COPR has no project zeno/scrcpy any more");
    assert_eq!(word("gone", ppa), "Launchpad has no PPA someone/thing any more");
    for api in ["ok", "closed", "broken"] {
        assert_eq!(word(api, copr), "None", "{api}");
        assert_eq!(word(api, ppa), "None", "{api}");
    }
    assert_eq!(word("gone", "https://example.com/repo"), "None");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn apts_sources_are_read_from_both_kinds_of_file() {
    let d = lab("apt");
    std::fs::create_dir_all(d.join("sources.list.d")).unwrap();
    let put = |f: &str, t: &str| std::fs::write(d.join(f), t).unwrap();
    put(
        "sources.list",
        "# deb http://no.example x main\ndeb-src http://src.example x main\ndeb http://archive.ubuntu.com/ubuntu noble main\n",
    );
    put(
        "sources.list.d/a.list",
        "deb [arch=amd64 signed-by=/k.gpg] https://a.example/apt/ stable main\ndeb https://flat.example/deb ./\n",
    );
    put(
        "sources.list.d/b.sources",
        "Types: deb deb-src\nURIs: https://b.example\nSuites: one two\nComponents: main\nSigned-By:\n -----BEGIN\n .\n URIs: https://key.example\n\n\
         Enabled: no\nTypes: deb\nURIs: https://off.example\nSuites: x\n",
    );
    let got = python(&d, "d.APT = sys.argv[2]; print(' '.join(s['id'] for s in d.of_apt()))", &[&d.to_string_lossy()]);
    assert_eq!(
        got,
        "http://archive.ubuntu.com/ubuntu/dists/noble https://a.example/apt/dists/stable https://flat.example/deb \
         https://b.example/dists/one https://b.example/dists/two"
    );
    let _ = std::fs::remove_dir_all(&d);
}
