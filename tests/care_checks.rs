//! The agent-leftovers cleanup, the health and backup checks: run against a throwaway home (agent leftovers, backup)
//! or read-only (health). Nothing outside the temporary folder changes.

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn plugins() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins")
}

struct Tmp(PathBuf);

impl Tmp {
    fn new(tag: &str) -> Tmp {
        let p = std::env::temp_dir().join(format!("penjing-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(p.join("home")).unwrap();
        Tmp(p)
    }
    fn home(&self) -> PathBuf {
        self.0.join("home")
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write(p: &Path, text: &str) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

/// Every file and folder under `p` dated `when` (touch -d), links not followed.
fn age(p: &Path, when: &str) {
    let ok =
        Command::new("find").arg(p).args(["-exec", "touch", "-h", "-d", when, "{}", "+"]).status().unwrap().success();
    assert!(ok);
}

fn run(home: &Path, exe: &Path, args: &[&str]) -> (bool, Value, String) {
    let o = Command::new(exe)
        .args(args)
        .env("HOME", home)
        .env_remove("XDG_DATA_HOME")
        .env_remove("XDG_CONFIG_HOME")
        .env("PENJING_PLUGIN_PATH", plugins())
        .env("PENJING_BACKUP_BIG_MB", "1")
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@t")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@t")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let v = serde_json::from_slice(&o.stdout).unwrap_or(Value::Null);
    (o.status.success(), v, String::from_utf8_lossy(&o.stderr).into_owned())
}

fn ids(v: &Value) -> Vec<String> {
    v["items"].as_array().unwrap().iter().map(|i| i["id"].as_str().unwrap().to_string()).collect()
}

fn job(home: &Path, id: &str, state: &str, updated: &str) -> PathBuf {
    let j = home.join(".claude/jobs").join(id);
    write(
        &j.join("state.json"),
        &format!(r#"{{"state":"{state}","updatedAt":"{updated}","cliVersion":"2.1.300","name":"job {id}"}}"#),
    );
    write(&j.join("timeline.jsonl"), "{}\n");
    write(&j.join("tmp/venv/pyvenv.cfg"), "home = /usr/bin\n");
    write(&j.join("tmp/run.log"), "x");
    j
}

#[test]
fn agent_leftovers_offers_only_what_it_knows() {
    let t = Tmp::new("agents");
    let h = t.home();
    let old = "2026-01-01T00:00:00.000Z";
    let offered = job(&h, "aaaaaaaa", "done", old);
    let stopped = job(&h, "abababab", "stopped", old);
    job(&h, "bbbbbbbb", "working", old);
    let extra = job(&h, "cccccccc", "done", old);
    write(&extra.join("notes.md"), "mine");
    let fresh_file = job(&h, "dddddddd", "done", old);
    let pinned = job(&h, "eeeeeeee", "done", old);
    write(&h.join(".claude/jobs/pins.json"), r#"["eeeeeeee"]"#);
    let busy = job(&h, "ffffffff", "done", old);
    job(&h, "11111111", "done", "2099-01-01T00:00:00.000Z");
    let strange = job(&h, "22222222", "done", old);
    write(&strange.join("state.json"), r#"{"status":"done"}"#);
    for j in std::fs::read_dir(h.join(".claude/jobs")).unwrap().flatten() {
        age(&j.path(), "2026-01-01");
    }
    age(&pinned, "2026-01-01");
    write(&fresh_file.join("tmp/new.txt"), "changed today");
    // Versions: Claude Code keeps the newest three; the launcher runs 1.0.1, an older one, which stays too.
    let vers = h.join(".local/share/claude/versions");
    for v in ["1.0.0", "1.0.1", "1.0.2", "1.0.10", "1.0.3", "1.0.4"] {
        write(&vers.join(v), "binary");
    }
    write(&vers.join("README"), "not a version");
    std::fs::create_dir_all(h.join(".local/bin")).unwrap();
    std::os::unix::fs::symlink(vers.join("1.0.1"), h.join(".local/bin/claude")).unwrap();
    // A link of the user's own to an old version keeps it.
    std::os::unix::fs::symlink(vers.join("1.0.0"), h.join(".local/bin/claude-old")).unwrap();
    write(&h.join(".config/Claude/vm_bundles/claudevm.bundle/sessiondata.img"), "work");
    // A process working inside a job's scratch folder keeps it.
    let mut sleeper = Command::new("sleep").arg("30").current_dir(busy.join("tmp")).spawn().unwrap();

    let exe = plugins().join("agent-leftovers/agent_leftovers.py");
    let (ok, v, err) = run(&h, &exe, &["clean", "--dry-run"]);
    assert!(ok, "{err}");
    let mut got = ids(&v);
    got.sort();
    assert_eq!(got, ["claude-code-1.0.2", "claude-desktop-vm", "claude-job-aaaaaaaa", "claude-job-abababab"], "{v}");
    // Plain line, date and state for the window; the date is the newest change, so never before the job's own record.
    let status = |id: &str| v["items"].as_array().unwrap().iter().find(|i| i["id"] == id).unwrap().clone();
    assert_eq!(status("claude-job-aaaaaaaa")["status"], "Job finished");
    assert_eq!(status("claude-job-abababab")["status"], "Job stopped");
    for i in v["items"].as_array().unwrap() {
        assert!(i["summary"].as_str().is_some_and(|s| !s.is_empty() && s.chars().count() <= 80), "{i}");
        assert!(i["modified"].is_i64() || i["modified"].is_u64(), "{i}");
    }
    // A job's working files are never ticked: an agent may have written work there.
    for i in v["items"].as_array().unwrap().iter().filter(|i| i["id"].as_str().unwrap().starts_with("claude-job-")) {
        assert_eq!(i["default"].as_bool(), Some(false), "{i}");
    }
    let vm = v["items"].as_array().unwrap().iter().find(|i| i["id"] == "claude-desktop-vm").unwrap();
    assert_eq!((vm["info"].as_bool(), vm["default"].as_bool()), (Some(true), Some(false)));
    assert!(
        err.contains("bbbbbbbb: working")
            && err.contains("cccccccc: other files")
            && err.contains("eeeeeeee: pinned")
            && err.contains("ffffffff: sleep"),
        "{err}"
    );

    // The engine never cleans an information row, even when named.
    let (ok, _, err) = run(
        &h,
        Path::new(env!("CARGO_BIN_EXE_penjing")),
        &["clean", "-p", "agent-leftovers", "-y", "claude-desktop-vm"],
    );
    assert!(!ok && err.contains("information only"), "{err}");

    // The plugin itself, asked to clean with no IDs, cleans nothing (never "everything it would offer").
    let (ok, v, err) = run(&h, &exe, &["clean"]);
    assert!(ok, "{err}");
    assert_eq!(
        (v["cleaned"].as_array().map(Vec::len), v["failed"].as_array().map(Vec::len)),
        (Some(0), Some(0)),
        "{v}"
    );
    assert!(offered.join("tmp/run.log").is_file(), "a clean with no IDs removed something");

    let all = [
        "claude-job-aaaaaaaa",
        "claude-job-abababab",
        "claude-code-1.0.0",
        "claude-code-1.0.2",
        "claude-desktop-vm",
        "claude-job-ffffffff",
    ];
    // 1.0.0 is linked from ~/.local/bin: refused like the information row and the busy job.
    let mut args = vec!["clean"];
    args.extend(all);
    let (ok, v, err) = run(&h, &exe, &args);
    sleeper.kill().ok();
    let _ = sleeper.wait();
    assert!(ok, "{err}");
    let mut cleaned: Vec<&str> = v["cleaned"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    cleaned.sort();
    assert_eq!(cleaned, ["claude-code-1.0.2", "claude-job-aaaaaaaa", "claude-job-abababab"], "{v}");
    let failed: Vec<&str> = v["failed"].as_array().unwrap().iter().filter_map(|f| f["id"].as_str()).collect();
    assert_eq!(failed, ["claude-code-1.0.0", "claude-desktop-vm", "claude-job-ffffffff"]);
    // The scratch folder is in the Trash and an empty one is back; the record stays; nothing else moved.
    for j in [&offered, &stopped] {
        assert!(j.join("state.json").is_file() && j.join("timeline.jsonl").is_file());
        assert_eq!(std::fs::read_dir(j.join("tmp")).unwrap().count(), 0);
    }
    let trashed: Vec<String> = std::fs::read_dir(h.join(".local/share/Trash/files"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(trashed.len(), 3, "{trashed:?}");
    for v in ["1.0.0", "1.0.1", "1.0.3", "1.0.4", "1.0.10"] {
        assert!(vers.join(v).is_file(), "{v}");
    }
    assert!(!vers.join("1.0.2").exists());
    assert!(
        busy.join("tmp/run.log").is_file()
            && extra.join("tmp/run.log").is_file()
            && pinned.join("tmp/run.log").is_file()
    );
    assert!(h.join(".config/Claude/vm_bundles/claudevm.bundle/sessiondata.img").is_file());
}

#[test]
fn agent_leftovers_keeps_all_on_an_unknown_layout() {
    let t = Tmp::new("agents-unknown");
    let h = t.home();
    job(&h, "aaaaaaaa", "done", "2026-01-01T00:00:00.000Z");
    age(&h.join(".claude/jobs"), "2026-01-01");
    write(&h.join(".claude/jobs/pins.json"), r#"{"pinned": "a new shape"}"#);
    // The launcher is a plain file, not the link the native installer makes.
    for v in ["1.0.0", "1.0.1", "1.0.2"] {
        write(&h.join(".local/share/claude/versions").join(v), "binary");
    }
    write(&h.join(".local/bin/claude"), "#!/bin/sh");
    let (ok, v, err) = run(&h, &plugins().join("agent-leftovers/agent_leftovers.py"), &["clean", "--dry-run"]);
    assert!(ok, "{err}");
    assert!(ids(&v).is_empty(), "{v}");
}

fn git(dir: &Path, args: &[&str]) {
    let o = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@t")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@t")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .unwrap();
    assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
}

fn repo(p: &Path) {
    std::fs::create_dir_all(p).unwrap();
    git(p, &["init", "-q", "-b", "main"]);
    write(&p.join("a.txt"), "a");
    git(p, &["add", "."]);
    git(p, &["commit", "-qm", "a"]);
}

fn checks(v: &Value, plugin: &str) -> Vec<(String, String, String)> {
    let p = v["plugins"].as_array().unwrap().iter().find(|p| p["plugin"] == plugin).unwrap_or_else(|| panic!("{v}"));
    p["result"]["checks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            (
                c["id"].as_str().unwrap().into(),
                c["state"].as_str().unwrap().into(),
                c["detail"].as_str().unwrap().into(),
            )
        })
        .collect()
}

#[test]
fn backup_check_names_what_exists_only_here() {
    let t = Tmp::new("backup");
    let h = t.home();
    repo(&h.join("dev/lonely"));
    let remote = t.0.join("remote.git");
    std::fs::create_dir_all(&remote).unwrap();
    git(&remote, &["init", "-q", "--bare"]);
    let ahead = h.join("dev/ahead");
    repo(&ahead);
    git(&ahead, &["remote", "add", "origin", remote.to_str().unwrap()]);
    git(&ahead, &["push", "-q", "origin", "main"]);
    write(&ahead.join("b.txt"), "b");
    git(&ahead, &["add", "."]);
    git(&ahead, &["commit", "-qm", "b"]);
    write(&ahead.join(".gitignore"), "data_local/\nnode_modules/\n.claude/\n");
    let big = vec![b'x'; 2 * 1024 * 1024];
    std::fs::create_dir_all(ahead.join("data_local")).unwrap();
    std::fs::write(ahead.join("data_local/set.bin"), &big).unwrap();
    std::fs::create_dir_all(ahead.join("node_modules")).unwrap();
    std::fs::write(ahead.join("node_modules/dep.bin"), &big).unwrap();
    // Ignored files beside a tracked one add up: two of 0.6 MB in results/ pass the 1 MB line together.
    write(&ahead.join("results/keep.txt"), "tracked");
    git(&ahead, &["add", "results/keep.txt", ".gitignore"]);
    git(&ahead, &["commit", "-qm", "results"]);
    write(&ahead.join(".gitignore"), "data_local/\nnode_modules/\n.claude/\nresults/*.csv\n");
    let part = vec![b'y'; 600 * 1024];
    std::fs::write(ahead.join("results/a.csv"), &part).unwrap();
    std::fs::write(ahead.join("results/b.csv"), &part).unwrap();
    std::fs::create_dir_all(ahead.join(".claude/worktrees/x")).unwrap();
    std::fs::write(ahead.join(".claude/worktrees/x/big.bin"), &big).unwrap();

    let (ok, v, err) = run(&h, Path::new(env!("CARGO_BIN_EXE_penjing")), &["checks", "-p", "backup-check", "--json"]);
    assert!(ok, "{err}");
    let c = checks(&v, "backup-check");
    let get = |id: &str| c.iter().find(|x| x.0 == id).unwrap_or_else(|| panic!("{id}: {c:?}"));
    assert!(["ok", "warn"].contains(&get("tools").1.as_str()));
    assert_eq!(get("no-remote").1, "warn");
    // ~/dev/ahead's only remote is a folder on this computer: named as such, not as a remote elsewhere.
    assert!(get("no-remote").2.contains("1 of 2") && get("no-remote").2.contains("~/dev/lonely"), "{c:?}");
    assert!(
        get("no-remote").2.contains("only a remote on this computer (a folder, not elsewhere): ~/dev/ahead"),
        "{c:?}"
    );
    assert_eq!(get("unpushed").1, "warn");
    assert!(get("unpushed").2.contains("~/dev/ahead (2 commits)"), "{c:?}");
    let ig = get("ignored-data");
    assert_eq!(ig.1, "warn");
    assert!(
        ig.2.contains("~/dev/ahead/data_local")
            && ig.2.contains("~/dev/ahead/results")
            && !ig.2.contains("node_modules")
            && !ig.2.contains(".claude"),
        "{ig:?}"
    );
    // No state says "safe": the words say what was looked at.
    assert!(c.iter().all(|x| x.1 != "ok" || !x.2.to_lowercase().contains("safe")));
}

#[test]
fn health_answers_in_the_contract_shape() {
    let (ok, v, err) = run(
        Path::new(&std::env::var("HOME").unwrap()),
        Path::new(env!("CARGO_BIN_EXE_penjing")),
        &["checks", "-p", "health", "--json"],
    );
    assert!(ok, "{err}");
    let c = checks(&v, "health");
    assert!(
        c.iter().any(|x| x.0 == "services") && c.iter().any(|x| x.0 == "boot") && c.iter().any(|x| x.0 == "fs-errors")
    );
    for (id, state, detail) in &c {
        assert!(["ok", "warn", "bad", "unknown"].contains(&state.as_str()), "{id}: {state}");
        assert!(!detail.is_empty(), "{id}");
    }
    // `penjing care` leaves the checks out: they take seconds.
    let (ok, v, _) =
        run(Path::new(&std::env::var("HOME").unwrap()), Path::new(env!("CARGO_BIN_EXE_penjing")), &["care", "--json"]);
    assert!(ok);
    assert!(v["plugins"].as_array().unwrap().iter().all(|p| p["plugin"] != "health" && p["plugin"] != "backup-check"));
}

#[test]
fn health_reads_kernel_lines_and_times() {
    let code = r#"
import sys; sys.path.insert(0, sys.argv[1]); import health as h
bad = ["BTRFS error (device nvme0n1p3): bdev /dev/nvme0n1p3 errs: wr 0, rd 1, flush 0, corrupt 0, gen 0",
       "EXT4-fs error (device sda1): ext4_find_entry:1455: inode #2: comm ls: reading directory lblock 0",
       "blk_update_request: I/O error, dev sda, sector 123 op 0x0:(READ)",
       "BTRFS warning (device dm-0): csum failed root 5 ino 257 off 0 csum 0x1 expected csum 0x2 mirror 1",
       "BTRFS: error (device nvme0n1p3) in btrfs_commit_transaction:2 errno=-5 IO failure", "BTRFS: Transaction aborted (error -5)",
       "BTRFS info (device dm-0): forced readonly", "EXT4-fs (sda1): Remounting filesystem read-only",
       "ata1.00: failed command: READ FPDMA QUEUED"]
fine = ["BTRFS info (device nvme0n1p3): first mount of filesystem", "EXT4-fs (sda1): mounted filesystem with ordered data mode",
        "ACPI Error: AE_NOT_FOUND, While resolving a named reference", "Memory cgroup out of memory: Killed process 1",
        "BTRFS error (device sdb1): unrecognized mount option 'x'"]
hit = lambda l: h.FS_ERROR.search(l) and not h.NOT_DAMAGE.search(l)
assert all(hit(l) for l in bad), [l for l in bad if not hit(l)]
assert not any(hit(l) for l in fine), [l for l in fine if hit(l)]
assert h.device_of("Buffer I/O error on dev sr0, logical block 0") == "sr0" and h.removable("sr0") and h.removable("loop3")
assert h.device_of("BTRFS warning (device dm-0): csum failed") == "dm-0"
assert abs(h.seconds("1min 2.500s") - 62.5) < 1e-9 and abs(h.seconds("566ms") - 0.566) < 1e-9
print("ok")
"#;
    let o = Command::new("python3").args(["-I", "-c", code]).arg(plugins().join("health")).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
}

#[test]
fn health_counts_each_fall_on_the_charger_on_its_own() {
    // (time, percent, UPower state): 1 charging, 2 discharging, 4 full, 5 at the charge limit.
    let code = r#"
import sys; sys.path.insert(0, sys.argv[1]); import health as h
w = h.worst_drain
assert w([]) is None
assert w([(1, 60, 1), (2, 50, 1), (3, 40, 1)])[:3] == (20, 60, 40)
# It charged back in between: two falls, the larger one counts, from where it charged to.
assert w([(1, 60, 5), (2, 30, 1), (3, 57, 1), (4, 33, 1)])[:3] == (30, 60, 30)
assert w([(1, 60, 1), (2, 55, 1), (3, 58, 1), (4, 50, 1)])[:3] == (8, 58, 50)
# Off the charger is no fall on it.
assert w([(1, 60, 1), (2, 50, 2), (3, 40, 1)]) is None
print("ok")
"#;
    let o = Command::new("python3").args(["-I", "-c", code]).arg(plugins().join("health")).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
}

#[test]
fn battery_names_every_other_tool_that_sets_the_limit() {
    // The plugin against a made-up system: its /etc and /sys under a temporary folder, systemctl and busctl stubs.
    let t = Tmp::new("battery");
    let root = t.0.clone();
    let etc = root.join("etc");
    write(&root.join("sys/BAT1/charge_control_end_threshold"), "60\n");
    write(
        &etc.join("systemd/system/asus-battery-threshold.service"),
        "[Service]\nExecStart=/bin/sh -c \"echo 80 > /sys/class/power_supply/BAT1/charge_control_end_threshold\"\n",
    );
    write(
        &etc.join("systemd/system/zz-other.service"),
        "[Service]\nExecStart=/bin/sh -c \"echo 90 > /sys/class/power_supply/BAT1/charge_control_end_threshold\"\n",
    );
    write(&etc.join("tlp.d/01-mine.conf"), "STOP_CHARGE_THRESH_BAT1=85\n");
    write(&root.join("bin/systemctl"), "#!/bin/sh\nexit 0\n");
    write(&root.join("bin/busctl"), "#!/bin/sh\necho \"b ${UPOWER_ON:-false}\"\n");
    for b in ["systemctl", "busctl"] {
        assert!(Command::new("chmod").arg("+x").arg(root.join("bin").join(b)).status().unwrap().success());
    }
    let src = std::fs::read_to_string(plugins().join("battery/battery.sh")).unwrap();
    let script = src
        .replace("/etc/", &format!("{}/", etc.display()))
        .replace("/sys/class/power_supply/BAT*", &format!("{}/sys/BAT*", root.display()));
    write(&root.join("battery.sh"), &script);
    let path = format!("{}:{}", root.join("bin").display(), std::env::var("PATH").unwrap());
    let status = |upower_on: &str| -> Value {
        let o = Command::new("bash")
            .arg(root.join("battery.sh"))
            .arg("status")
            .env("PATH", &path)
            .env("UPOWER_ON", upower_on)
            .output()
            .unwrap();
        serde_json::from_slice(&o.stdout).unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&o.stdout)))
    };
    let v = status("false");
    let titles: Vec<&str> = v["warnings"].as_array().unwrap().iter().map(|w| w["title"].as_str().unwrap()).collect();
    assert!(titles.iter().any(|t| t.contains("start-up service")), "{titles:?}");
    assert!(titles.iter().any(|t| t.contains("TLP")), "{titles:?}");
    assert!(titles.iter().any(|t| t.contains("changed since the last start")), "{titles:?}");
    assert_eq!(v["settings"][0]["locked"], "");
    // The system's own setting on: Penjing shows it and does not set the limit.
    let v = status("true");
    assert!(v["settings"][0]["locked"].as_str().unwrap().contains("Preserve Battery Health"));
    let o = Command::new("bash")
        .arg(root.join("battery.sh"))
        .args(["set", "charge-limit", "70"])
        .env("PATH", &path)
        .env("UPOWER_ON", "true")
        .output()
        .unwrap();
    assert!(!o.status.success() && String::from_utf8_lossy(&o.stderr).contains("Maximize Charge"));
    assert_eq!(std::fs::read_to_string(root.join("sys/BAT1/charge_control_end_threshold")).unwrap(), "60\n");
}
