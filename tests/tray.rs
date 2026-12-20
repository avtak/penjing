//! penjing-tray on a private session bus (its own dbus-daemon, as dbus-run-session starts): it registers with a
//! stand-in for the top bar, shows the count from the reminder's cache, lists its menu, stays one, and quits from
//! its menu. Nothing reaches the real session bus or the display. Skipped where dbus-daemon is not installed.

#[path = "../src/bin/penjing-tray/dbus.rs"]
mod dbus;

use dbus::{Bus, Value};
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const WATCHER: &str = "org.kde.StatusNotifierWatcher";

struct Daemon(Child);
impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn tray(addr: &str, home: &Path, args: &[&str]) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_penjing-tray"));
    c.args(args)
        .env("DBUS_SESSION_BUS_ADDRESS", addr)
        .env("HOME", home)
        .env("XDG_STATE_HOME", home.join("state"))
        .env("XDG_RUNTIME_DIR", home.join("run"))
        .env("XDG_DATA_HOME", home.join("share"))
        .env("XDG_DATA_DIRS", home.join("none"))
        // No check and no window from here: the programs do not exist.
        .env("PENJING_BIN", home.join("no-penjing"))
        .env("PENJING_CUI_BIN", home.join("no-penjing-cui"))
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    c
}

fn wait_exit(c: &mut Child, secs: u64) -> Option<i32> {
    let until = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < until {
        if let Ok(Some(s)) = c.try_wait() {
            return s.code();
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = c.kill();
    let _ = c.wait();
    None
}

#[test]
fn the_tray_registers_lists_its_menu_and_quits() {
    if Command::new("dbus-daemon").arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_err() {
        eprintln!("dbus-daemon is not installed: skipped");
        return;
    }
    let home = std::env::temp_dir().join(format!("penjing-tray-bus-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(home.join("state/penjing")).unwrap();
    std::fs::create_dir_all(home.join("run")).unwrap();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    std::fs::write(
        home.join("state/penjing/reminder.json"),
        format!(r#"{{"counts":{{"system":2,"flatpak":1}},"checked":{now}}}"#),
    )
    .unwrap();

    let sock = home.join("bus");
    let mut d = Command::new("dbus-daemon")
        .args(["--session", "--nofork", "--nosyslog", "--print-address=1"])
        .arg(format!("--address=unix:path={}", sock.display()))
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(d.stdout.take().unwrap()).read_line(&mut line).unwrap();
    let _daemon = Daemon(d);
    let addr = line.trim().to_string();
    assert!(addr.starts_with("unix:"), "{addr}");

    // Without a top bar, it says so and ends.
    assert_eq!(tray(&addr, &home, &["--probe"]).status().unwrap().code(), Some(2));
    assert_eq!(tray(&addr, &home, &[]).status().unwrap().code(), Some(2));

    // The stand-in for the top bar.
    let mut bar = Bus::connect(&addr).unwrap();
    assert!(bar.request_name(WATCHER).unwrap());
    assert_eq!(tray(&addr, &home, &["--probe"]).status().unwrap().code(), Some(0));

    let mut t = tray(&addr, &home, &[]).spawn().unwrap();
    let until = Instant::now() + Duration::from_secs(10);
    let service = loop {
        assert!(Instant::now() < until, "the tray never registered");
        if let Some(m) = bar.next(Duration::from_millis(200)).unwrap()
            && m.member == "RegisterStatusNotifierItem"
        {
            bar.tx.reply(&m, vec![]).unwrap();
            break m.arg(0).and_then(Value::as_str).unwrap().to_string();
        }
    };
    assert!(service.starts_with("org.kde.StatusNotifierItem-"), "{service}");

    let wait = Duration::from_secs(5);
    let props = bar
        .call_wait(
            &service,
            "/StatusNotifierItem",
            "org.freedesktop.DBus.Properties",
            "GetAll",
            vec![Value::s("org.kde.StatusNotifierItem")],
            wait,
        )
        .unwrap();
    let p = &props.body[0];
    assert_eq!(p.get("Title").and_then(Value::as_str), Some("Penjing"));
    assert_eq!(p.get("Status").and_then(Value::as_str), Some("Active"));
    assert_eq!(p.get("Menu").and_then(Value::as_str), Some("/MenuBar"));
    assert_eq!(p.get("ItemIsMenu").and_then(Value::as_bool), Some(false));
    assert!(!p.get("IconPixmap").unwrap().items().is_empty(), "a picture when the theme has no icon");
    let tip = p.get("ToolTip").unwrap().items();
    assert!(tip[3].as_str().unwrap().starts_with("3 updates are waiting."), "{tip:?}");

    let layout = bar
        .call_wait(
            &service,
            "/MenuBar",
            "com.canonical.dbusmenu",
            "GetLayout",
            vec![Value::I32(0), Value::I32(-1), Value::Array("s".into(), vec![])],
            wait,
        )
        .unwrap();
    assert_eq!(layout.signature, "u(ia{sv}av)");
    let labels: Vec<String> = layout.body[1].items()[2]
        .items()
        .iter()
        .map(|c| c.items()[1].get("label").and_then(Value::as_str).unwrap_or("-").to_string())
        .collect();
    assert_eq!(labels, ["Open Penjing", "3 updates waiting", "Check now", "-", "Quit"]);

    // One icon only: a second start ends at once, quietly.
    assert_eq!(tray(&addr, &home, &[]).status().unwrap().code(), Some(0));

    // The engine sees the icon (its lock), so a reminder does not repeat it.
    let lock = home.join("run/penjing-tray.lock");
    let f = std::fs::File::open(&lock).unwrap();
    assert!(matches!(f.try_lock_shared(), Err(std::fs::TryLockError::WouldBlock)));
    drop(f);

    // Quit, from the menu.
    let quit = vec![Value::I32(5), Value::s("clicked"), Value::v(Value::I32(0)), Value::U32(0)];
    bar.call_wait(&service, "/MenuBar", "com.canonical.dbusmenu", "Event", quit, wait).unwrap();
    assert_eq!(wait_exit(&mut t, 5), Some(0), "the tray did not quit");

    // --quit reaches a running one too.
    let mut t2 = tray(&addr, &home, &[]).spawn().unwrap();
    let until = Instant::now() + Duration::from_secs(10);
    while bar.next(Duration::from_millis(200)).unwrap().is_none_or(|m| m.member != "RegisterStatusNotifierItem") {
        assert!(Instant::now() < until, "the second tray never registered");
    }
    assert_eq!(tray(&addr, &home, &["--quit"]).status().unwrap().code(), Some(0));
    assert_eq!(wait_exit(&mut t2, 5), Some(0));
    let _ = std::fs::remove_dir_all(&home);
}
