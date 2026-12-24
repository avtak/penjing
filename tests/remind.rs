//! `penjing remind` end to end, on a private home: a fake source with two updates, and stand-ins for
//! `notify-send`, `systemctl` and `curl` that only write down what they were asked. Nothing real is touched: no
//! desktop notification, no timer, no network. It checks what the reminder promises: it notifies once, it runs
//! the source with PENJING_NO_PROMPT=1 and no stdin, it records nothing in the history, it contacts GitHub only
//! when reminders are on and at most once a day, and the switch enables and disables the timer.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

struct Lab {
    dir: PathBuf,
}

fn write_exec(path: &Path, text: &str) {
    use std::os::unix::fs::PermissionsExt;
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// The ids of the plugins that ship with penjing: all switched off in the lab, so only the fake source runs.
fn shipped_ids() -> Vec<String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins");
    let mut ids = vec![];
    for d in fs::read_dir(root).unwrap().flatten() {
        if let Ok(t) = fs::read_to_string(d.path().join("plugin.toml"))
            && let Some(id) =
                t.lines().find_map(|l| l.strip_prefix("id = ")).map(|v| v.trim().trim_matches('"').to_string())
        {
            ids.push(id);
        }
    }
    ids
}

impl Lab {
    fn new(name: &str) -> Lab {
        let dir = std::env::temp_dir().join(format!("penjing-remind-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let lab = Lab { dir };
        let d = &lab.dir;
        fs::create_dir_all(d.join("home/.config/penjing")).unwrap();
        let off: Vec<String> = shipped_ids().iter().map(|i| format!("\"{i}\"")).collect();
        fs::write(d.join("home/.config/penjing/config.toml"), format!("disabled = [{}]\n", off.join(", "))).unwrap();
        // The fake source: two updates; it writes down the environment it was run with.
        write_exec(
            &d.join("plugins/fakeup/fakeup.sh"),
            &format!(
                "#!/bin/sh\necho \"no_prompt=$PENJING_NO_PROMPT stdin_is_tty=$([ -t 0 ] && echo yes || echo no)\" >> {}/plugin.log\n\
                 case \"$1\" in check) echo '{{\"updates\":[{{\"id\":\"a\"}},{{\"id\":\"b\"}}]}}' ;; *) exit 2 ;; esac\n",
                d.display()
            ),
        );
        fs::write(
            d.join("plugins/fakeup/plugin.toml"),
            "contract = 1\nid = \"fakeup\"\nname = \"Fake source\"\nkind = \"packages\"\nexec = \"fakeup.sh\"\nsubcommands = [\"check\"]\n",
        )
        .unwrap();
        // notify-send: knows actions; writes each notification down (and prints no click).
        write_exec(
            &d.join("bin/notify-send"),
            &format!(
                "#!/bin/sh\nif [ \"$1\" = --help ]; then echo '  -A, --action=[NAME=]Text'; exit 0; fi\nprintf '%s\\n' \"$*\" >> {}/notify.log\n",
                d.display()
            ),
        );
        // gdbus: the notification server's capabilities (buttons); with a file `no-server`, no server answers.
        write_exec(
            &d.join("bin/gdbus"),
            &format!(
                "#!/bin/sh\necho \"$*\" >> {dir}/gdbus.log\n[ -f {dir}/no-server ] && exit 1\n\
                 case \"$*\" in *GetCapabilities*) echo \"(['actions', 'body'],)\" ;; esac\n",
                dir = d.display()
            ),
        );
        // systemctl --user: a timer that is loaded; enable/disable flip a file.
        write_exec(
            &d.join("bin/systemctl"),
            &format!(
                "#!/bin/sh\nstate={dir}/timer-state\n[ -f $state ] || echo disabled > $state\n\
                 case \"$2\" in\n show) echo LoadState=loaded; echo UnitFileState=$(cat $state) ;;\n enable) echo enabled > $state ;;\n disable) echo disabled > $state ;;\n esac\n\
                 echo \"$*\" >> {dir}/systemctl.log\n",
                dir = d.display()
            ),
        );
        // curl: GitHub's latest release, and a note of each call.
        write_exec(
            &d.join("bin/curl"),
            &format!("#!/bin/sh\necho \"$*\" >> {dir}/curl.log\ncat {dir}/release.json\n", dir = d.display()),
        );
        fs::write(
            d.join("release.json"),
            r#"{"tag_name":"v9.9.9","html_url":"https://github.com/avtak/penjing/releases/tag/v9.9.9","draft":false,"prerelease":false}"#,
        )
        .unwrap();
        lab
    }

    fn penjing(&self, args: &[&str]) -> std::process::Output {
        let path = format!("{}:{}", self.dir.join("bin").display(), std::env::var("PATH").unwrap_or_default());
        Command::new(env!("CARGO_BIN_EXE_penjing"))
            .args(args)
            .env("HOME", self.dir.join("home"))
            .env("PATH", path)
            .env("PENJING_PLUGIN_PATH", self.dir.join("plugins"))
            .env_remove("XDG_CONFIG_HOME")
            // Its own runtime folder: a top bar icon running on this computer must not count as the lab's.
            .env("XDG_RUNTIME_DIR", &self.dir)
            .env_remove("XDG_STATE_HOME")
            .env_remove("PENJING_CALLER")
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }

    fn read(&self, f: &str) -> String {
        fs::read_to_string(self.dir.join(f)).unwrap_or_default()
    }

    fn history(&self) -> String {
        self.read("home/.local/state/penjing/history.jsonl")
    }

    fn state(&self) -> serde_json::Value {
        serde_json::from_str(&self.read("home/.local/state/penjing/reminder.json")).unwrap()
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn notifies_once_quietly_and_records_nothing() {
    let lab = Lab::new("quiet");
    let o = lab.penjing(&["remind"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let sent = lab.read("notify.log");
    assert_eq!(sent.lines().count(), 1, "one notification: {sent}");
    assert!(sent.contains("2 updates are waiting") && sent.contains("--action=default=Open Penjing"), "{sent}");
    assert!(lab.read("plugin.log").contains("no_prompt=1 stdin_is_tty=no"), "{}", lab.read("plugin.log"));
    assert_eq!(lab.state()["counts"]["fakeup"], 2);
    assert!(lab.history().is_empty(), "a reminder is not a change: {}", lab.history());
    assert!(lab.read("curl.log").is_empty(), "reminders are off: GitHub is not asked");
    // Again, at once: the same count is not announced twice.
    lab.penjing(&["remind"]);
    assert_eq!(lab.read("notify.log").lines().count(), 1);
}

#[test]
fn with_no_notification_server_nothing_waits_for_a_click() {
    let lab = Lab::new("noserver");
    fs::write(lab.dir.join("no-server"), "").unwrap();
    let start = std::time::Instant::now();
    let o = lab.penjing(&["remind"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(start.elapsed() < std::time::Duration::from_secs(30), "returned at once, not after the click wait");
    assert!(lab.read("notify.log").is_empty(), "notify-send is not started without a server");
    assert!(lab.read("gdbus.log").contains("GetCapabilities"), "{}", lab.read("gdbus.log"));
    assert_eq!(lab.state()["counts"]["fakeup"], 2, "the count is still kept for the window and the icon");
}

#[test]
fn the_switch_turns_the_timer_on_and_off_and_the_newest_version_is_asked_once_a_day() {
    let lab = Lab::new("switch");
    let status = |lab: &Lab| -> serde_json::Value {
        serde_json::from_slice(&lab.penjing(&["remind", "status", "--json"]).stdout).unwrap()
    };
    assert_eq!(status(&lab)["on"], false);
    assert_eq!(status(&lab)["available"], true);

    let o = lab.penjing(&["remind", "on"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(
        lab.read("systemctl.log").contains("--user enable --now penjing-remind.timer"),
        "{}",
        lab.read("systemctl.log")
    );
    assert_eq!(status(&lab)["on"], true);
    assert!(
        lab.read("home/.config/penjing/config.toml").contains("[reminders]"),
        "{}",
        lab.read("home/.config/penjing/config.toml")
    );
    assert!(
        lab.history().contains("\"remind\"") && lab.history().contains("\"on\""),
        "the switch is a change: {}",
        lab.history()
    );

    // On: the run asks GitHub once, names the newer version in the notification, and remembers it.
    lab.penjing(&["remind"]);
    let curl = lab.read("curl.log");
    assert_eq!(curl.lines().count(), 1, "{curl}");
    assert!(
        curl.contains("https://api.github.com/repos/avtak/penjing/releases/latest") && curl.contains("--proto =https"),
        "{curl}"
    );
    assert!(lab.read("notify.log").contains("Penjing 9.9.9 is out."), "{}", lab.read("notify.log"));
    let st = status(&lab);
    assert_eq!(st["latest"]["version"], "9.9.9");
    assert_eq!(st["latest"]["newer"], true);

    // Another run (the count notice is due again): GitHub is not asked a second time that day, and the version is
    // not named a second time.
    let path = lab.dir.join("home/.local/state/penjing/reminder.json");
    let mut v = lab.state();
    v["notified_at"] = 0.into();
    fs::write(&path, v.to_string()).unwrap();
    lab.penjing(&["remind"]);
    assert_eq!(lab.read("curl.log").lines().count(), 1, "at most once a day");
    let notes = lab.read("notify.log");
    assert_eq!(notes.lines().count(), 2, "{notes}");
    assert_eq!(notes.matches("9.9.9").count(), 1, "named once: {notes}");

    // A reply that is not a release of this project is not trusted.
    fs::write(
        lab.dir.join("release.json"),
        r#"{"tag_name":"v10.0.0","html_url":"https://example.com/x","draft":false}"#,
    )
    .unwrap();
    let mut v = lab.state();
    v["latest"]["asked"] = 0.into();
    v["latest"]["version"] = "".into();
    fs::write(&path, v.to_string()).unwrap();
    lab.penjing(&["remind"]);
    assert_eq!(lab.read("curl.log").lines().count(), 2);
    assert!(status(&lab)["latest"].is_null() || status(&lab)["latest"]["version"] != "10.0.0");

    let o = lab.penjing(&["remind", "off"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(lab.read("systemctl.log").contains("--user disable --now penjing-remind.timer"));
    assert_eq!(status(&lab)["on"], false);
}

#[test]
fn an_agent_cannot_flip_the_switch() {
    let lab = Lab::new("agent");
    let path = format!("{}:{}", lab.dir.join("bin").display(), std::env::var("PATH").unwrap_or_default());
    let o = Command::new(env!("CARGO_BIN_EXE_penjing"))
        .args(["remind", "on"])
        .env("HOME", lab.dir.join("home"))
        .env("PATH", path)
        .env("PENJING_CALLER", "agent")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(!o.status.success());
    assert!(lab.read("systemctl.log").is_empty(), "the timer was not touched");
}

#[test]
fn without_a_timer_file_the_switch_says_so() {
    let lab = Lab::new("missing");
    write_exec(&lab.dir.join("bin/systemctl"), "#!/bin/sh\necho LoadState=not-found\n");
    let o = lab.penjing(&["remind", "on"]);
    assert!(!o.status.success());
    assert!(String::from_utf8_lossy(&o.stderr).contains("not installed"), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(!lab.read("home/.config/penjing/config.toml").contains("reminders"), "nothing is remembered as on");
}

/// The notification waits minutes for a click. Who updates everything meanwhile must not be told about it again: the
/// reminder used to write its old count back (review 24.12.2026).
#[test]
fn what_happens_while_the_notification_waits_is_kept() {
    let lab = Lab::new("meanwhile");
    let d = lab.dir.display();
    write_exec(
        &lab.dir.join("plugins/fakeup/fakeup.sh"),
        &format!(
            "#!/bin/sh\n[ -e {d}/all-done ] && echo '{{\"updates\":[]}}' || echo '{{\"updates\":[{{\"id\":\"a\"}}]}}'\n"
        ),
    );
    // The user updates everything, and the window checks, while the notification is on the screen.
    write_exec(
        &lab.dir.join("bin/notify-send"),
        &format!(
            "#!/bin/sh\nif [ \"$1\" = --help ]; then echo '--action'; exit 0; fi\ntouch {d}/all-done\nsleep 1.1\n{} check --json > {d}/checked\n",
            env!("CARGO_BIN_EXE_penjing")
        ),
    );
    let o = lab.penjing(&["remind"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(lab.read("checked").contains("fakeup"), "the check ran");
    let st = lab.state();
    assert_eq!((&st["counts"]["fakeup"], &st["notified_count"]), (&0.into(), &0.into()), "{st}");
}
