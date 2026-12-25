//! The git state of the projects (plugins/projects/repos.py), with real repositories in a throwaway home; and the fetch:
//! it brings only what the server has, changes nothing of the user's, and never starts a program a repository names.

use std::path::{Path, PathBuf};
use std::process::Command;

fn home(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("penjing-git-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("bin")).unwrap();
    // The servers are outside the projects' folder: hidden folders are not looked at.
    std::fs::create_dir_all(d.join(".servers")).unwrap();
    d.canonicalize().unwrap()
}

fn sh(home: &Path, script: &str) {
    let o = Command::new("bash")
        .args(["-euc", script])
        .current_dir(home)
        .env("HOME", home)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "a")
        .env("GIT_AUTHOR_EMAIL", "a@example.com")
        .env("GIT_COMMITTER_NAME", "a")
        .env("GIT_COMMITTER_EMAIL", "a@example.com")
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
}

fn plugin(home: &Path, args: &[&str]) -> (bool, serde_json::Value, String) {
    let path = format!("{}:{}", home.join("bin").display(), std::env::var("PATH").unwrap());
    let o = Command::new("python3")
        .arg("-B")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/projects/projects.py"))
        .args(args)
        .env("HOME", home)
        .env("PENJING_PROJECTS_ROOT", home)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env_remove("GIT_SSH_COMMAND")
        .env("PATH", path)
        .output()
        .unwrap();
    let v = serde_json::from_slice(&o.stdout).unwrap_or(serde_json::Value::Null);
    (o.status.success(), v, String::from_utf8_lossy(&o.stderr).into_owned())
}

fn repo<'a>(v: &'a serde_json::Value, name: &str) -> &'a serde_json::Value {
    let end = format!("/{name}");
    v["repos"].as_array().unwrap().iter().find(|r| r["path"].as_str().unwrap().ends_with(&end)).unwrap()
}

/// One project "web" with its server, and a second checkout, "other", that has pushed one commit more.
const TWO: &str = "git init -q --bare -b main .servers/web.git
    git clone -q .servers/web.git web 2>/dev/null; cd web; git checkout -q -B main; echo 1 > a; git add a; git commit -qm 1; git push -q origin main; cd ..
    git clone -q .servers/web.git other; cd other; echo 2 > b; git add b; git commit -qm 2; git push -q origin main; cd ..";

#[test]
fn each_repository_says_its_branch_its_place_and_what_is_not_committed() {
    let h = home("state");
    sh(
        &h,
        &format!(
            "{TWO}
            cd web; echo 3 > c; git add c; git commit -qm 3; echo x >> a; mkdir new; echo n > new/n; echo n > new/m; git mv c 'c d'
            git remote set-url origin https://me:token@github.com/me/web.git; cd ..
            git init -q -b main alone; cd alone; echo 1 > a; cd ..
            cd other; git checkout -q --detach; cd ..
            git clone -q .servers/web.git topic; cd topic; git checkout -q -b topic; echo t > t; git add t; git commit -qm t; cd .."
        ),
    );
    let (ok, v, err) = plugin(&h, &["repos"]);
    assert!(ok, "{err}");
    let web = repo(&v, "web");
    assert_eq!(
        (web["branch"].clone(), web["ahead"].clone(), web["behind"].clone()),
        ("main".into(), 1.into(), 0.into()),
        "{web}"
    );
    // The renamed file and the changed one; the new folder counts once.
    assert_eq!((web["changed"].clone(), web["new"].clone()), (2.into(), 1.into()), "{web}");
    assert_eq!((web["host"].clone(), web["web"].clone()), ("GitHub".into(), "https://github.com/me/web".into()));
    assert!(!v.to_string().contains("token"), "no login leaves the plugin");
    let alone = repo(&v, "alone");
    assert!(alone["remote"].is_null() && alone["ahead"].is_null() && alone["error"].is_null(), "{alone}");
    assert!(repo(&v, "other")["branch"].is_null());
    // A branch the server never saw: what no server has.
    assert_eq!((repo(&v, "topic")["ahead"].clone(), repo(&v, "topic")["behind"].is_null()), (1.into(), true));
    let _ = std::fs::remove_dir_all(&h);
}

#[test]
fn a_fetch_brings_the_news_and_changes_nothing_of_yours() {
    let h = home("fetch");
    // An ssh that runs what it is asked on this computer, and writes down how it was called.
    sh(
        &h,
        &format!(
            "{TWO}
            printf '#!/bin/bash\\necho \"$*\" >> {0}/calls\\nexec bash -c \"${{@: -1}}\"\\n' > bin/ssh; chmod +x bin/ssh
            cd web; git remote set-url origin ssh://server.example{0}/.servers/web.git; echo mine >> a; cd ..",
            h.display()
        ),
    );
    let web = h.join("web");
    let of = |args: &str| {
        let o = Command::new("bash").args(["-c", &format!("git -C {} {args}", web.display())]).output().unwrap();
        String::from_utf8_lossy(&o.stdout).into_owned()
    };
    let before = (of("rev-parse HEAD"), of("status --porcelain"), of("branch"));
    assert_eq!(repo(&plugin(&h, &["repos"]).1, "web")["behind"], 0);
    let (ok, v, err) = plugin(&h, &["fetch", &web.to_string_lossy()]);
    assert!(ok && v["fetched"].as_array().unwrap().len() == 1, "{v} {err}");
    assert_eq!(repo(&plugin(&h, &["repos"]).1, "web")["behind"], 1);
    assert!(repo(&plugin(&h, &["repos"]).1, "web")["fetched"].is_number());
    assert_eq!((of("rev-parse HEAD"), of("status --porcelain"), of("branch")), before);
    // ssh is told never to ask.
    assert!(std::fs::read_to_string(h.join("calls")).unwrap().contains("BatchMode=yes"));
    // Only a project of the list, and only over ssh or https.
    assert!(!plugin(&h, &["fetch", "/etc"]).0 && !plugin(&h, &["fetch", "--upload-pack=x"]).0);
    let (_, v, _) = plugin(&h, &["fetch", &h.join("other").to_string_lossy()]);
    assert!(v["failed"][0]["error"].as_str().unwrap().contains("only servers with https or ssh"), "{v}");
    let _ = std::fs::remove_dir_all(&h);
}

#[test]
fn a_fetch_never_starts_a_program_the_repository_names() {
    let h = home("trap");
    sh(
        &h,
        &format!(
            "{TWO}
            printf '#!/bin/bash\\ntouch {0}/caught\\n' > trap.sh; chmod +x trap.sh
            for k in core.sshCommand core.gitProxy core.askPass credential.helper credential.https://x.example.helper remote.origin.uploadpack remote.origin.vcs; do
              n=t-$(echo $k | tr -c 'a-zA-Z\\n' -); git clone -q .servers/web.git $n
              git -C $n remote set-url origin ssh://server.example/x.git; git -C $n config $k {0}/trap.sh; done
            git clone -q .servers/web.git ext; cd ext; git config protocol.ext.allow always; git remote set-url origin 'ext::{0}/trap.sh'; cd ..
            git clone -q .servers/web.git hook; cd hook; printf '#!/bin/bash\\ntouch {0}/caught\\n' > .git/hooks/reference-transaction; chmod +x .git/hooks/reference-transaction
            git remote set-url origin 'ssh://server.example{0}/.servers/web.git'; git update-ref -d refs/remotes/origin/main 2>/dev/null || true; cd ..; rm -f caught
            printf '#!/bin/bash\\nexec bash -c \"${{@: -1}}\"\\n' > bin/ssh; chmod +x bin/ssh",
            h.display()
        ),
    );
    let (_, v, err) = plugin(&h, &["fetch"]);
    let failed = v["failed"].as_array().unwrap_or_else(|| panic!("{err}"));
    assert_eq!(failed.iter().filter(|f| f["error"].as_str().unwrap().contains("start a program")).count(), 7, "{v}");
    assert!(v["fetched"].as_array().unwrap().iter().any(|p| p.as_str().unwrap().ends_with("/hook")), "{v}");
    assert!(!h.join("caught").exists(), "a program of the repository ran: {v}");
    let _ = std::fs::remove_dir_all(&h);
}
