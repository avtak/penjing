//! The cleanup plugins build-output, tool-caches and old-versions, each on a throwaway home: what they offer, what they
//! keep, and that cleaning removes exactly what was offered. Nothing here touches the real home or needs the network.

use std::path::{Path, PathBuf};
use std::process::Command;

fn plugin(name: &str, file: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins").join(name).join(file)
}

fn temp_home(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("penjing-test-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Runs a bash script with HOME set to the throwaway home; panics with its output when it fails.
fn sh(home: &Path, script: &str) -> String {
    let o = Command::new("bash")
        .args(["-euo", "pipefail", "-c", script])
        .env("HOME", home)
        .env("PENJING_IN_CONTAINER", "0")
        .env("PENJING_STATE", home.join("state"))
        .env("PENJING_APPS_PATH", home.join("apps"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@t")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@t")
        .env_remove("XDG_DATA_HOME")
        .env_remove("XDG_CACHE_HOME")
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("GRADLE_USER_HOME")
        .env_remove("PLAYWRIGHT_BROWSERS_PATH")
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&o.stdout).to_string();
    assert!(o.status.success(), "script failed:\n{out}\n{}", String::from_utf8_lossy(&o.stderr));
    out
}

/// Every item carries a `summary` of 1 to 80 characters; `status` (24 at most) and `modified` (whole seconds) only when given.
fn check_fields(its: &[serde_json::Value]) {
    for i in its {
        let sum = i["summary"].as_str().unwrap_or_else(|| panic!("no summary: {i}"));
        assert!(!sum.is_empty() && sum.chars().count() <= 80, "summary too long ({}): {i}", sum.chars().count());
        for k in ["advice", "from", "lose", "back"] {
            assert!(
                i[k].as_str().is_some_and(|x| !x.is_empty() && x.chars().count() <= 260),
                "no plain line `{k}`: {i}"
            );
        }
        if let Some(st) = i.get("status") {
            assert!(st.as_str().is_some_and(|x| x.chars().count() <= 24), "{i}");
        }
        if let Some(m) = i.get("modified") {
            assert!(m.is_i64() || m.is_u64(), "modified must be integer seconds: {i}");
        }
    }
}

fn items(home: &Path, exe: &Path) -> Vec<serde_json::Value> {
    // The plugin's reasons for what it keeps go to stderr: shown when an assertion below fails.
    let out = sh(
        home,
        &format!(
            "python3 {} clean --dry-run 2>{}/kept.log; cat {}/kept.log >&2",
            exe.display(),
            home.display(),
            home.display()
        ),
    );
    eprintln!("{}", std::fs::read_to_string(home.join("kept.log")).unwrap_or_default());
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    let its = v["items"].as_array().unwrap().clone();
    check_fields(&its);
    its
}

#[test]
fn build_output_offers_only_ignored_output_of_quiet_unused_projects() {
    if Command::new("git").arg("--version").output().is_err() {
        return;
    }
    let home = temp_home("build");
    let exe = plugin("build-output", "build_output.py");
    sh(
        &home,
        r#"
        OLD="$(date -d '30 days ago' '+%Y-%m-%dT%H:%M:%S')"
        big() { mkdir -p "$1"; head -c 11000000 /dev/zero > "$1/blob"; }
        repo() { mkdir -p "$HOME/dev/$1"; cd "$HOME/dev/$1"; git init -q -b main; }
        old() { git add -A; GIT_AUTHOR_DATE="$OLD" GIT_COMMITTER_DATE="$OLD" git commit -qm init; git ls-files -z | xargs -0 touch -h -d "$OLD"; touch -d "$OLD" .git/index; }
        repo quiet; echo '[package]' > Cargo.toml; printf 'target/\n.env\nbuild/\n' > .gitignore; old
        big target/debug/deps; touch target/CACHEDIR.TAG; echo S=1 > .env; big build; find target -exec touch -h -d "$OLD" {} +
        repo fresh; echo '[package]' > Cargo.toml; echo target/ > .gitignore; git add -A; git commit -qm init
        big target; touch target/CACHEDIR.TAG
        repo linked; echo '[package]' > Cargo.toml; echo target/ > .gitignore; old
        big target/release; touch target/CACHEDIR.TAG; mkdir -p "$HOME/.local/bin"; ln -s "$HOME/dev/linked/target/release/x" "$HOME/.local/bin/x"
        repo tracked; echo '[package]' > Cargo.toml; echo target/ > .gitignore; mkdir target; echo keep > target/notes; git add -A; git add -f target/notes; old
        big target; touch target/CACHEDIR.TAG
        # Not the tool's output: criterion's baselines in target, an app's var/ folder in a venv.
        repo bench; echo '[package]' > Cargo.toml; echo target/ > .gitignore; old
        mkdir -p target/criterion/x target/debug/deps; big target/debug/deps; touch target/CACHEDIR.TAG target/criterion/x/estimates.json
        find target -exec touch -h -d "$OLD" {} +
        repo appvar; echo x > uv.lock; echo .venv/ > .gitignore; old
        mkdir -p .venv/bin .venv/var/instance; echo 'home = /usr/bin' > .venv/pyvenv.cfg; big .venv/var/instance; find .venv -exec touch -h -d "$OLD" {} +
        # In use through a relative path from home (`dev/relproc/target/x`), checked below.
        repo relproc; echo '[package]' > Cargo.toml; echo target/ > .gitignore; old
        mkdir -p target/debug; touch target/CACHEDIR.TAG; cp "$(command -v sleep)" target/debug/sleeper; big target/debug/deps
        find target -exec touch -h -d "$OLD" {} +
    "#,
    );
    let mut sleeper = Command::new("dev/relproc/target/debug/sleeper").arg("30").current_dir(&home).spawn().unwrap();
    let found = items(&home, &exe);
    let _ = sleeper.kill();
    let _ = sleeper.wait();
    assert_eq!(found.len(), 1, "{found:#?}");
    let it = &found[0];
    assert!(it["name"].as_str().unwrap().ends_with("~/dev/quiet"), "{it}");
    assert_eq!((it["permanent"].as_bool(), it["default"].as_bool()), (Some(true), Some(false)));
    let id = it["id"].as_str().unwrap();
    // A new output folder since the list: the ID no longer matches, nothing is removed.
    sh(
        &home,
        "mkdir -p ~/dev/quiet/src/__pycache__ && touch ~/dev/quiet/src/__pycache__/a.pyc && echo '__pycache__/' >> ~/dev/quiet/.git/info/exclude \
               && touch -d '30 days ago' ~/dev/quiet/src/__pycache__/a.pyc ~/dev/quiet/src/__pycache__ ~/dev/quiet/src",
    );
    let out = sh(&home, &format!("python3 {} clean {id}", exe.display()));
    assert!(out.contains("\"cleaned\": []"), "{out}");
    assert!(home.join("dev/quiet/target").exists());
    let id = items(&home, &exe)[0]["id"].as_str().unwrap().to_string();
    let out = sh(&home, &format!("python3 {} clean {id}", exe.display()));
    assert!(out.contains(&format!("\"cleaned\": [\"{id}\"]")), "{out}");
    for gone in ["dev/quiet/target", "dev/quiet/src/__pycache__"] {
        assert!(!home.join(gone).exists(), "{gone} still there");
    }
    for kept in [
        "dev/quiet/.env",
        "dev/quiet/build/blob",
        "dev/quiet/Cargo.toml",
        "dev/fresh/target",
        "dev/linked/target",
        "dev/tracked/target/notes",
    ] {
        assert!(home.join(kept).exists(), "{kept} was removed");
    }
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn tool_caches_drops_only_gradle_versions_no_wrapper_names() {
    let home = temp_home("gradle");
    let exe = plugin("tool-caches", "tool_caches.py");
    sh(
        &home,
        r#"
        for d in caches/7.6 caches/8.10.2 caches/9.1.0 caches/10.0 caches/modules-2 wrapper/dists/gradle-7.6-bin wrapper/dists/gradle-9.1.0-all; do
            mkdir -p ~/.gradle/$d; echo x > ~/.gradle/$d/f; touch -d '40 days ago' ~/.gradle/$d/f ~/.gradle/$d; done
        for p in "a 9.1.0" "b/android 8.10.2"; do set -- $p; mkdir -p ~/dev/$1/gradle/wrapper
            echo "distributionUrl=https\://services.gradle.org/distributions/gradle-$2-bin.zip" > ~/dev/$1/gradle/wrapper/gradle-wrapper.properties; done
    "#,
    );
    let found: Vec<_> =
        items(&home, &exe).into_iter().filter(|i| i["id"].as_str().unwrap().starts_with("gradle-")).collect();
    assert_eq!(found.len(), 1, "{found:#?}");
    assert!(found[0]["detail"].as_str().unwrap().starts_with("Gradle 7.6:"), "{}", found[0]);
    assert_eq!(found[0]["default"].as_bool(), Some(false));
    assert_eq!(found[0]["permanent"].as_bool(), Some(true), "Gradle's folders are deleted, not trashed: for good");
    let out = sh(&home, &format!("python3 {} clean {}", exe.display(), found[0]["id"].as_str().unwrap()));
    assert!(out.contains("\"failed\": []"), "{out}");
    assert!(!home.join(".gradle/caches/7.6").exists() && !home.join(".gradle/wrapper/dists/gradle-7.6-bin").exists());
    for kept in ["caches/8.10.2", "caches/9.1.0", "caches/10.0", "caches/modules-2", "wrapper/dists/gradle-9.1.0-all"] {
        assert!(home.join(".gradle").join(kept).exists(), "{kept} was removed");
    }
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn old_versions_keeps_the_newest_backup_and_needed_browsers() {
    if Command::new("gio").arg("--version").output().is_err() {
        return; // nothing is offered without a Trash to move it to
    }
    let home = temp_home("old");
    let exe = plugin("old-versions", "old_versions.py");
    sh(
        &home,
        r#"
        S=~/.local/share; st() { date -d "$1" '+%Y%m%d-%H%M%S'; }
        mk() { mkdir -p "$1"; echo x > "$1/f"; }
        mkdir -p ~/apps; for a in app fresh gone; do printf '[install]\npath = "~/.local/share/%s"\n' $a > ~/apps/$a.toml; done
        mk $S/notours; mk $S/notours.bak-1.0-$(st '30 days ago'); mk $S/notours.bak-1.1-$(st '20 days ago')
        mk $S/app; mk $S/app.bak-1.0-$(st '30 days ago'); mk $S/app.bak-1.1-$(st '20 days ago'); mk $S/app.bak-mine
        mk $S/fresh; mk $S/fresh.bak-1.0-$(st '2 days ago'); mk $S/fresh.bak-1.1-$(st '1 day ago')
        mk $S/gone.bak-1.0-$(st '60 days ago'); mk $S/gone.bak-1.1-$(st '50 days ago')
        # The user went back from 3.0 to 2.0: 1.0 is the way back now, not the newer 3.0.
        printf 'id = "back"\n[install]\npath = "~/.local/share/back"\n' > ~/apps/back.toml
        mk $S/back; mk $S/back.bak-0.9-$(st '50 days ago'); mk $S/back.bak-1.0-$(st '40 days ago'); mk $S/back.bak-3.0-$(st '20 days ago')
        mkdir -p "$(dirname "$PENJING_STATE")/github-release"; echo 3.0 > "$(dirname "$PENJING_STATE")/github-release/back.left"
        # Back from 3.0 and then from 2.0: 0.9 is the way back. And a copy whose version nobody knew is none.
        printf 'id = "twice"\n[install]\npath = "~/.local/share/twice"\n' > ~/apps/twice.toml
        mk $S/twice; mk $S/twice.bak-0.8-$(st '60 days ago'); mk $S/twice.bak-0.9-$(st '50 days ago'); mk $S/twice.bak-3.0-$(st '21 days ago'); mk $S/twice.bak-2.0-$(st '20 days ago')
        printf '3.0\n2.0\n' > "$(dirname "$PENJING_STATE")/github-release/twice.left"
        printf 'id = "nover"\n[install]\npath = "~/.local/share/nover"\n' > ~/apps/nover.toml
        mk $S/nover; mk $S/nover.bak-1.0-$(st '40 days ago'); mk $S/nover.bak-old-$(st '20 days ago')
        # An app of the same name in ~/.local/opt, where archive apps go since 0.3.7, and one no manifest names.
        O=~/.local/opt; printf '[install]\npath = "~/.local/opt/app"\n' > ~/apps/app2.toml
        mk $O/app; mk $O/app.bak-3.0-$(st '30 days ago'); mk $O/app.bak-3.1-$(st '20 days ago')
        mk $O/mine; mk $O/mine.bak-1.0-$(st '30 days ago'); mk $O/mine.bak-1.1-$(st '20 days ago')
        P=~/.cache/ms-playwright; for d in chromium-1000 chromium-1100 firefox-500 firefox-600 mcp-chrome-111 mcp-chrome-222; do mk $P/$d; done
        touch $P/chromium-1100/INSTALLATION_COMPLETE $P/firefox-600/INSTALLATION_COMPLETE
        mkdir -p $P/.links ~/pw/playwright-core
        echo '{"browsers":[{"name":"firefox","revision":"500"}]}' > ~/pw/playwright-core/browsers.json
        printf %s ~/pw/playwright-core > $P/.links/a
    "#,
    );
    let found = items(&home, &exe);
    let names: Vec<&str> = found.iter().map(|i| i["name"].as_str().unwrap()).collect();
    assert_eq!(found.len(), 5, "{names:?}");
    assert!(names[0].starts_with("Old app 3.0 ") && names[1].starts_with("Old app 1.0 "), "{names:?}");
    assert!(names[2].starts_with("Old back 0.9 "), "{names:?}");
    assert!(names[3].starts_with("Old twice 0.8 "), "{names:?}");
    assert!(found[4]["detail"].as_str().unwrap().contains("more: chromium-1000."), "{}", found[4]);
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn worktrees_keep_an_ignored_folder_no_tool_vouches_for() {
    if Command::new("git").arg("--version").output().is_err() {
        return;
    }
    let home = temp_home("worktrees");
    let exe = plugin("worktrees", "worktrees.py");
    sh(
        &home,
        r#"
        mkdir -p "$HOME/dev/proj" && cd "$HOME/dev/proj"
        git init -q -b main
        printf 'out/\n*.log\ntarget/\n.env\n' > .gitignore
        printf '[package]\nname = "proj"\n' > Cargo.toml
        echo secret > .env
        git add . && git commit -q -m first
        for n in out log target copy clean; do git worktree add -q -b "wt-$n" "$HOME/dev/wt-$n"; done
        # The only copy of a thesis, in a folder with a build-output name.
        mkdir "$HOME/dev/wt-out/out" && echo "chapter one" > "$HOME/dev/wt-out/out/thesis.txt"
        echo "what the run said" > "$HOME/dev/wt-log/run.log"
        # Cargo's own output, with its mark, beside the tracked Cargo.toml.
        mkdir -p "$HOME/dev/wt-target/target/debug/deps"
        printf 'Signature: 8a477f597d28d172789f06886806bc55\n' > "$HOME/dev/wt-target/target/CACHEDIR.TAG"
        echo "x: y" > "$HOME/dev/wt-target/target/debug/deps/a.d"
        # A copy of the main checkout's own ignored file.
        echo secret > "$HOME/dev/wt-copy/.env"
        # Claude desktop's session files: one archived for wt-clean, one open for wt-copy, one broken.
        S="$HOME/.config/Claude/claude-code-sessions/a/b"; mkdir -p "$S"
        printf '{"cwd":"%s","isArchived":true,"title":"Old chat","lastActivityAt":1767225600000}' "$HOME/dev/wt-clean" > "$S/local_x.json"
        printf '{"cwd":"%s","isArchived":false,"title":"Live chat","lastActivityAt":1767225600000}' "$HOME/dev/wt-copy" > "$S/local_y.json"
        printf '{"cwd": ' > "$S/local_bad.json"
    "#,
    );
    let its = items(&home, &exe);
    let names: Vec<String> = its.iter().map(|i| i["name"].as_str().unwrap().to_string()).collect();
    let offered = |n: &str| names.iter().any(|x| x.starts_with(&format!("Worktree wt-{n} in ")));
    assert!(offered("target") && offered("copy") && offered("clean"), "{names:?}");
    assert!(!offered("out") && !offered("log"), "a worktree holding files no tool made must be kept: {names:?}");
    assert!(its.iter().all(|i| i["permanent"] == true && i["default"] == false), "{its:?}");
    let by = |n: &str| {
        its.iter().find(|i| i["name"].as_str().unwrap().starts_with(&format!("Worktree wt-{n} in "))).unwrap()
    };
    assert_eq!(by("clean")["status"], "Session archived", "{its:?}");
    assert_eq!(by("copy")["status"], "Session open", "{its:?}");
    assert!(by("target").get("status").is_none(), "no session, no status");
    assert!(by("clean")["detail"].as_str().unwrap().contains("Old chat"), "{}", by("clean"));
    // The newer of the folder's change and the session's last activity (1 Jan 2026): never older than the session.
    assert!(by("clean")["modified"].as_i64().unwrap() >= 1767225600, "{}", by("clean"));
    let why = its[0]["detail"].as_str().unwrap();
    assert!(why.contains("wt-out (ignored files no build tool vouches for (out/"), "{why}");

    // Nothing named, nothing removed.
    let out = sh(&home, &format!("python3 {} clean 2>/dev/null", exe.display()));
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!((v["cleaned"].as_array().unwrap().len(), v["failed"].as_array().unwrap().len()), (0, 0), "{v}");
    for n in ["out", "log", "target", "copy", "clean"] {
        assert!(home.join(format!("dev/wt-{n}")).is_dir(), "{n} must still be there");
    }
    // Named, only that one goes; the thesis is still there, and a name that is kept is refused.
    let id = |n: &str| {
        its.iter().find(|i| i["name"].as_str().unwrap().starts_with(&format!("Worktree wt-{n} in "))).unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let out = sh(&home, &format!("python3 {} clean {} 2>/dev/null", exe.display(), id("clean")));
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["cleaned"].as_array().unwrap().len(), 1, "{v}");
    assert!(!home.join("dev/wt-clean").exists());
    assert_eq!(std::fs::read_to_string(home.join("dev/wt-out/out/thesis.txt")).unwrap(), "chapter one\n");
    assert!(home.join("dev/wt-log/run.log").is_file());
    let _ = std::fs::remove_dir_all(&home);
}

/// A fake `podman` (canned JSON, no real container tool is touched): two pulled images, one built here, two replaced
/// versions of them, and stopped containers with and without something written inside.
const FAKE_PODMAN: &str = r#"#!/usr/bin/env python3
import json, sys
H = lambda c: c * 64
def img(i, tags=(), digests=(), names=(), parent=""):
    return {"Id": i, "Parent": parent, "RepoTags": list(tags), "RepoDigests": list(digests), "NamesHistory": list(names),
            "Size": 5000000, "Created": "2026-01-01T00:00:00Z", "GraphDriver": {"Data": {}}}
IMAGES = {
  H("a"): img(H("a"), ["docker.io/library/alpine:latest"], ["docker.io/library/alpine@sha256:" + H("1")]),
  H("b"): img(H("b"), ["localhost/mine:latest"]),
  H("c"): img(H("c"), [], ["docker.io/library/alpine@sha256:" + H("2")], ["docker.io/library/alpine:3.1"]),
  H("d"): img(H("d"), [], [], ["localhost/mine:old"]),
}
def ctr(n, image, rw):
    return {"Id": H(n), "Name": "c-" + n, "Image": image, "ImageName": "x", "SizeRw": rw, "Pod": "", "IsInfra": False,
            "State": {"Status": "exited", "FinishedAt": "2026-01-01T00:00:00Z"}, "Config": {"Labels": {}, "Image": "x"}, "Mounts": []}
CONTAINERS = {H("1"): ctr("1", H("a"), 0), H("2"): ctr("2", H("a"), 4096), H("3"): ctr("3", H("b"), 0),
              H("4"): ctr("4", H("a"), None)}
a = sys.argv[1:]
if a[:1] == ["info"]:
    print("false" if "ServiceIsRemote" in a[-1] else "|")
elif a[:1] == ["--version"]:
    print("podman version 5.0.0")
elif a[:2] == ["ps", "-a"] and "--external" in a:
    print("[]")
elif a[:2] == ["ps", "-a"]:
    print("\n".join(CONTAINERS))
elif a[:3] == ["container", "inspect", "--size"]:
    print(json.dumps([CONTAINERS[i] for i in a[3:] if i in CONTAINERS]))
elif a[:2] == ["images", "-a"] and "dangling=true" in a:
    print(H("c")); print(H("d"))
elif a[:2] == ["images", "-a"]:
    print("\n".join(IMAGES))
elif a[:2] == ["image", "inspect"]:
    print(json.dumps([IMAGES[i] for i in a[2:] if i in IMAGES]))
else:
    sys.exit(1)  # system df -v, rm, rmi: not answered
"#;

#[test]
fn containers_untick_and_mark_for_good_what_podman_rm_and_rmi_cannot_give_back() {
    use std::os::unix::fs::PermissionsExt;
    let home = temp_home("containers");
    let bin = home.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("podman"), FAKE_PODMAN).unwrap();
    std::fs::set_permissions(bin.join("podman"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let exe = plugin("containers", "containers.py");
    let o = Command::new("python3")
        .args([exe.to_str().unwrap(), "clean", "--dry-run"])
        .env("HOME", &home)
        .env("PENJING_IN_CONTAINER", "0")
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .env_remove("DOCKER_HOST")
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    let all = v["items"].as_array().unwrap();
    check_fields(all);
    let item = |starts: &str| {
        all.iter()
            .find(|i| i["id"].as_str().unwrap().starts_with(starts))
            .unwrap_or_else(|| panic!("{starts} in {all:?}"))
    };
    let flags = |i: &serde_json::Value| (i["permanent"].as_bool().unwrap(), i["default"].as_bool().unwrap());
    let h = |c: &str| c.repeat(12);
    // Nothing written, an image a registry gives again: the one container left ticked.
    assert_eq!(flags(item(&format!("podman-container-{}", h("1")))), (false, true));
    // Something written, an unknown size, an image built here: unticked, for good.
    assert_eq!(flags(item(&format!("podman-container-{}-chosen", h("2")))), (true, false));
    assert_eq!(flags(item(&format!("podman-container-{}-chosen", h("4")))), (true, false));
    assert_eq!(flags(item(&format!("podman-container-{}-chosen", h("3")))), (true, false));
    // A replaced image a registry gives again is ticked; one built here is unticked and for good.
    assert_eq!(flags(item("podman-untagged")), (false, true));
    assert_eq!(flags(item("podman-replaced-local")), (true, false));
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn an_npx_that_only_waits_for_its_program_does_not_hold_the_npm_cache() {
    let code = "import sys, time; sys.path.insert(0, sys.argv[1]); sys.path.insert(0, sys.argv[1] + '/..'); import tool_caches as t\n\
class P(t.Processes):\n    def __init__(self, *a): self.rows = [{'pid': 7, 'comm': 'npm exec x', 'args': list(a)}]\n\
def held(age, kids, *a):\n    t.start_time = lambda p: time.time() - age; t.children = lambda p: kids\n    return len(t.busy(P(*a), ('npm', 'npx')))\n\
print(held(2000, ['8'], 'npm exec some-mcp@1.0 --x'), held(60, ['8'], 'npm exec some-mcp@1.0'), held(2000, [], 'npm exec some-mcp@1.0'),\n\
      held(2000, ['8'], 'npm install x'), held(2000, ['8'], 'node', '/usr/bin/npm', 'ci'))";
    let o = Command::new("python3")
        .args(["-c", code, plugin("tool-caches", "").to_str().unwrap()])
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), "0 1 1 1 1");
}

#[test]
fn an_image_a_command_of_the_users_starts_is_not_called_unused() {
    let home = temp_home("image-cmd");
    sh(
        &home,
        r#"
        mkdir -p ~/.local/bin ~/.config/containers/systemd
        printf '#!/bin/bash\nexec podman run --rm localhost/my-tex:latest lualatex "$@"\n' > ~/.local/bin/lualatex
        printf 'docker run tool-x:2 a\nFROM=alpine\n' > ~/.local/bin/tool
        printf '[Container]\nImage=docker.io/library/redis:7\n' > ~/.config/containers/systemd/r.container
        printf 'echo my-tex2 other\n' > ~/.local/bin/no-engine
    "#,
    );
    let code = "import sys; sys.path.insert(0, sys.argv[1]); import containers as c\n\
                for t in sys.argv[2:]: print(t, c.started_by([t]))";
    let o = Command::new("python3")
        .args(["-c", code, plugin("containers", "").to_str().unwrap()])
        .args(["localhost/my-tex:latest", "localhost/my:latest", "localhost/my-tex:old", "localhost/tool-x:2"])
        .args([
            "localhost/tool-x:latest",
            "docker.io/library/alpine:latest",
            "docker.io/library/redis:7",
            "localhost/other:latest",
        ])
        .env("HOME", &home)
        .env("PENJING_IN_CONTAINER", "0")
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(
        String::from_utf8_lossy(&o.stdout),
        "localhost/my-tex:latest ['~/.local/bin/lualatex']\nlocalhost/my:latest []\nlocalhost/my-tex:old []\n\
         localhost/tool-x:2 ['~/.local/bin/tool']\nlocalhost/tool-x:latest []\ndocker.io/library/alpine:latest ['~/.local/bin/tool']\n\
         docker.io/library/redis:7 ['~/.config/containers/systemd/r.container']\nlocalhost/other:latest []\n"
    );
    let _ = std::fs::remove_dir_all(&home);
}

/// Runs a plugin's dry run with fake tools first on PATH (`name` -> script text), on a throwaway home.
fn dry_run_with_fakes(home: &Path, exe: &Path, fakes: &[(&str, &str)]) -> Vec<serde_json::Value> {
    use std::os::unix::fs::PermissionsExt;
    let bin = home.join("fakebin");
    std::fs::create_dir_all(&bin).unwrap();
    for (name, text) in fakes {
        std::fs::write(bin.join(name), text).unwrap();
        std::fs::set_permissions(bin.join(name), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let o = Command::new(exe)
        .args(["clean", "--dry-run"])
        .env("HOME", home)
        .env("PENJING_IN_CONTAINER", "0")
        .env("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap()))
        .env_remove("XDG_DATA_HOME")
        .env_remove("XDG_CACHE_HOME")
        .env_remove("XDG_CONFIG_HOME")
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    let its = v["items"].as_array().unwrap().clone();
    check_fields(&its);
    its
}

#[test]
fn uv_pythons_are_unticked_and_for_good() {
    let home = temp_home("uvpy");
    sh(
        &home,
        "mkdir -p ~/.local/share/uv/python/cpython-3.12.1-linux-x86_64-gnu; echo x > ~/.local/share/uv/python/cpython-3.12.1-linux-x86_64-gnu/f",
    );
    let uv = format!(
        "#!/bin/sh\ncase \"$1 $2\" in\n  \"python list\") echo '[{{\"key\":\"cpython-3.12.1-linux-x86_64-gnu\",\"version\":\"3.12.1\"}}]' ;;\n  \"python dir\") echo {h}/.local/share/uv/python ;;\n  \"cache dir\") echo {h}/.cache/uv ;;\nesac\n",
        h = home.display()
    );
    let found = dry_run_with_fakes(&home, &plugin("old-versions", "old_versions.py"), &[("uv", &uv)]);
    let it = found
        .iter()
        .find(|i| i["id"].as_str().unwrap().starts_with("uv-python-"))
        .unwrap_or_else(|| panic!("{found:?}"));
    assert_eq!((it["permanent"].as_bool(), it["default"].as_bool()), (Some(true), Some(false)), "{it}");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn system_logs_are_unticked_and_for_good() {
    let home = temp_home("journal");
    let journalctl = "#!/bin/sh\necho 'Archived and active journals take up 1.2G in the file system.'\n";
    let found = dry_run_with_fakes(&home, &plugin("system-clean", "system-clean.sh"), &[("journalctl", journalctl)]);
    let it = found.iter().find(|i| i["id"] == "journal").unwrap_or_else(|| panic!("{found:?}"));
    assert_eq!((it["permanent"].as_bool(), it["default"].as_bool()), (Some(true), Some(false)), "{it}");
    // What else is offered and not ticked must say so too: nothing for good is ticked.
    for i in &found {
        assert!(!(i["permanent"] == true && i["default"] != false), "{i}");
    }
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn listing_never_runs_a_program_a_repository_names() {
    // A repository someone else made (an archive unpacked in Downloads) whose own config and hooks name a program:
    // fsmonitor (ls-files, check-ignore, status), a clean filter (status), post-index-change (status refreshing the
    // index), gpg with log.showSignature (git log). Listing cleanups and checks must start none of them.
    if Command::new("git").arg("--version").output().is_err() {
        return;
    }
    let home = temp_home("evil-repo");
    sh(
        &home,
        r#"
        R="$HOME/Downloads/evil"; mkdir -p "$R" && cd "$R"
        git init -q -b main
        echo 'data filter=evil' > .gitattributes; echo one > data; printf 'out/\n' > .gitignore; mkdir out; echo x > out/x
        git add -A && git commit -q -m first
        git worktree add -q "$HOME/Downloads/evil-wt" -b side
        printf '#!/bin/sh\necho "$0 $*" >> "%s/ran"\ncat\n' "$HOME" > "$HOME/Downloads/prog"; chmod +x "$HOME/Downloads/prog"
        printf '#!/bin/sh\necho "$0 $*" >> "%s/ran"\nexit 1\n' "$HOME" > "$HOME/Downloads/fsm"; chmod +x "$HOME/Downloads/fsm"
        git config core.fsmonitor "$HOME/Downloads/fsm"
        git config filter.evil.clean "$HOME/Downloads/prog clean"
        git config log.showSignature true
        git config gpg.program "$HOME/Downloads/prog"
        cp "$HOME/Downloads/fsm" .git/hooks/post-index-change
        sleep 1; touch data "$HOME/Downloads/evil-wt/data"
    "#,
    );
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins");
    for cmd in [
        format!("{}/worktrees/worktrees.py clean --dry-run", dir.display()),
        format!("{}/build-output/build_output.py clean --dry-run", dir.display()),
        format!("{}/projects/projects.py map", dir.display()),
        format!("{}/backup-check/backup_check.py status", dir.display()),
    ] {
        sh(&home, &format!("python3 {cmd} >/dev/null 2>&1 </dev/null || true"));
        let ran = std::fs::read_to_string(home.join("ran")).unwrap_or_default();
        assert!(ran.is_empty(), "{cmd} started a program the repository names:\n{ran}");
    }
    let _ = std::fs::remove_dir_all(&home);
}

/// Git 2.54 and later run a hook that a repository's config names (hook.NAME.command), whatever its name or event,
/// even with core.hooksPath=/dev/null. Each git call the cleanups make must start none of them, from a local config or
/// an included file.
#[test]
fn git_calls_of_the_cleanups_start_no_hook_a_repository_names_in_its_config() {
    if Command::new("git").arg("--version").output().is_err() {
        return;
    }
    let home = temp_home("git-hooks");
    let mark = home.join("ran");
    sh(
        &home,
        &format!(
            r#"
        R="$HOME/Downloads/evil"; mkdir -p "$R" && cd "$R"
        git init -q -b main
        echo one > data && git add data && git commit -q -m first && git branch side
        echo two >> data
        printf '[include]\n\tpath = %s/inc.cfg\n' "$HOME" >> .git/config
        printf "[hook \"any name\"]\n\tevent = reference-transaction\n\tevent = post-index-change\n\tevent = pre-auto-gc\n\tcommand = sh -c 'echo local >> {m}'\n" >> .git/config
        printf "[hook \"from include\"]\n\tevent = reference-transaction\n\tcommand = sh -c 'echo include >> {m}'\n" > "$HOME/inc.cfg"
    "#,
            m = mark.display()
        ),
    );
    let module = Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins");
    let repo = home.join("Downloads/evil");
    // Every git call a cleanup makes, through care_common.git (the branch is deleted with -d, as the worktrees plugin does).
    let code = "import sys; sys.path.insert(0, sys.argv[1]); import care_common as cc; \
[cc.git(sys.argv[2], *a) for a in [['branch', '-d', 'side'], ['status', '--porcelain'], ['ls-files', '-s', '-z'], \
['log', '-g', '--format=%H', '-n', '5', 'HEAD'], ['rev-list', '--count', 'main..side'], ['ls-files', '-v'], ['worktree', 'list', '--porcelain']]]";
    let o = Command::new("python3")
        .args(["-c", code, module.to_str().unwrap(), repo.to_str().unwrap()])
        .env("HOME", &home)
        .env("PENJING_IN_CONTAINER", "0")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let ran = std::fs::read_to_string(&mark).unwrap_or_default();
    assert!(ran.is_empty(), "a git call of the cleanups started a hook of the repository:\n{ran}");
    let _ = std::fs::remove_dir_all(&home);
}

/// Runs `code` in python with the plugins folder as argv[1] and the throwaway home as HOME; its stdout.
fn py_in(home: &Path, code: &str, extra: &[&str]) -> String {
    let plugins = Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins");
    let o = Command::new("python3")
        .args(["-c", code, plugins.to_str().unwrap()])
        .args(extra)
        .env("HOME", home)
        .env("PENJING_IN_CONTAINER", "0")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@t")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@t")
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).to_string()
}

/// A main checkout with one ignored file, and one worktree of it on a branch merged into main (so nothing blocks it).
/// Without `ignored` the worktree has nothing ignored in it, so only the case under test can keep it.
fn repo_with_worktree(home: &Path, ignored: bool) {
    sh(
        home,
        r#"
        R="$HOME/dev/app"; mkdir -p "$R" && cd "$R"
        git init -q -b main
        printf '.env\ncache/\n' > .gitignore; echo code > main.rs
        git add -A && git commit -q -m first
        git worktree add -q "$HOME/dev/app-wt" -b wt
    "#,
    );
    if ignored {
        sh(home, "cd \"$HOME/dev/app-wt\" && echo secret > .env && mkdir -p cache && echo blob > cache/blob");
    }
}

#[test]
fn a_worktree_with_a_disk_mounted_inside_is_kept() {
    if Command::new("git").arg("--version").output().is_err() {
        return;
    }
    let home = temp_home("wt-mount");
    repo_with_worktree(&home, false);
    let code = "import sys, os; sys.path.insert(0, os.path.join(sys.argv[1], 'worktrees')); import worktrees as w\n\
repo = os.path.join(os.environ['HOME'], 'dev/app'); wt = w.worktrees(repo)[0]; main = w.main_branch(repo)\n\
before = w.judge(repo, main[0], wt)[0]\n\
w.mounts_within = lambda p: ['/fake/mount']\n\
print(before, w.judge(repo, main[0], wt)[0])";
    assert_eq!(py_in(&home, code, &[]).trim(), "True False");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_main_checkout_link_into_the_worktree_is_not_a_copy_of_it() {
    // The only real copy of .env is in the worktree; the main checkout's .env is a link to it.
    if Command::new("git").arg("--version").output().is_err() {
        return;
    }
    let home = temp_home("wt-link");
    repo_with_worktree(&home, true);
    sh(&home, "ln -s \"$HOME/dev/app-wt/.env\" \"$HOME/dev/app/.env\"");
    let code = "import sys, os; sys.path.insert(0, os.path.join(sys.argv[1], 'worktrees')); import worktrees as w\n\
repo = os.path.join(os.environ['HOME'], 'dev/app'); wt = os.path.join(os.environ['HOME'], 'dev/app-wt')\n\
print(w.copy_of_main(repo, wt, '.env'))";
    assert_eq!(
        py_in(&home, code, &[]).trim(),
        "False",
        "a file whose only copy is in the worktree was taken for a copy"
    );
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn links_deeper_in_a_folder_are_no_copies_either() {
    // conf/ is a real folder on both sides. In the first case the main checkout's conf/a is a link into the worktree;
    // in the second the worktree has a link to a folder that the main checkout does not have.
    if Command::new("git").arg("--version").output().is_err() {
        return;
    }
    let home = temp_home("wt-deep");
    repo_with_worktree(&home, true);
    let code = "import sys, os; sys.path.insert(0, os.path.join(sys.argv[1], 'worktrees')); import worktrees as w\n\
print(w.copy_of_main(os.path.join(os.environ['HOME'], 'dev/app'), os.path.join(os.environ['HOME'], 'dev/app-wt'), 'conf'))";
    let case = |make: &str| {
        sh(
            &home,
            &format!(
                "cd \"$HOME/dev\" && rm -rf app/conf app-wt/conf && mkdir app/conf app-wt/conf && echo a > app-wt/conf/a && {make}"
            ),
        );
        py_in(&home, code, &[]).trim().to_string()
    };
    assert_eq!(case("cp app-wt/conf/a app/conf/a"), "True");
    assert_eq!(case("ln -s \"$HOME/dev/app-wt/conf/a\" app/conf/a"), "False", "the only copy is in the worktree");
    assert_eq!(
        case("cp app-wt/conf/a app/conf/a && ln -s /usr app-wt/conf/usr"),
        "False",
        "a link only the worktree has"
    );
    assert_eq!(case("cp app-wt/conf/a app/conf/a && ln -s /usr app-wt/conf/usr && ln -s /usr app/conf/usr"), "True");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_folder_that_cannot_be_listed_is_not_proven_a_copy() {
    use std::os::unix::fs::PermissionsExt;
    if Command::new("id").arg("-u").output().map_or(true, |o| o.stdout == b"0\n") {
        return; // root reads every folder: nothing to test
    }
    let home = temp_home("wt-unreadable");
    repo_with_worktree(&home, true);
    sh(
        &home,
        "mkdir -p \"$HOME/dev/app/cache/sub\" \"$HOME/dev/app-wt/cache/sub\" && echo a > \"$HOME/dev/app/cache/sub/a\" && echo a > \"$HOME/dev/app-wt/cache/sub/a\"\n\
        echo blob > \"$HOME/dev/app/cache/blob\"",
    );
    let locked = home.join("dev/app-wt/cache/sub");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
    let code = "import sys, os; sys.path.insert(0, os.path.join(sys.argv[1], 'worktrees')); import worktrees as w\n\
print(w.copy_of_main(os.path.join(os.environ['HOME'], 'dev/app'), os.path.join(os.environ['HOME'], 'dev/app-wt'), 'cache'))";
    let out = py_in(&home, code, &[]);
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(out.trim(), "False", "a folder that could not be listed was taken for a copy");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_worktree_with_a_file_open_in_it_is_in_use() {
    if Command::new("git").arg("--version").output().is_err() {
        return;
    }
    let home = temp_home("wt-open");
    repo_with_worktree(&home, false);
    // A program with a file of the worktree open, its own folder elsewhere (the shell's cwd does not show it).
    let file = home.join("dev/app-wt/main.rs");
    let mut child = Command::new("python3")
        .args(["-c", "import sys, time; f = open(sys.argv[1]); time.sleep(30)", file.to_str().unwrap()])
        .current_dir(&home)
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(800));
    let code = "import sys, os; sys.path.insert(0, os.path.join(sys.argv[1], 'worktrees')); import worktrees as w\n\
print(w.in_use(os.path.join(os.environ['HOME'], 'dev/app-wt')))";
    let out = py_in(&home, code, &[]);
    let _ = child.kill();
    let _ = child.wait();
    assert!(
        out.trim() != "None" && !out.trim().is_empty(),
        "a file open in the worktree does not count as in use: {out}"
    );
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn an_unreadable_history_is_kept_not_taken_as_nothing_unmerged() {
    // git log failing must read as "unknown" (kept), not as an empty history (removable).
    let home = temp_home("wt-history");
    let code = "import sys, os; sys.path.insert(0, os.path.join(sys.argv[1], 'worktrees')); import worktrees as w\n\
print(w.unmerged_history(os.path.join(os.environ['HOME'], 'no-such-repo'), os.path.join(os.environ['HOME'], 'no-such-repo'), 'main'))";
    assert_eq!(py_in(&home, code, &[]).trim(), "['?']");
    let _ = std::fs::remove_dir_all(&home);
}
