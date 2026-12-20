//! Penjing in the top bar: the window's side. The icon is its own small program, `penjing-tray`; the window only
//! asks whether the desktop shows such icons, starts it, asks it to quit, and writes or removes its login entry.
//! Closing the window always ends the window.
//!
//! PENJING_TRAY_BIN overrides where `penjing-tray` is (the screenshots use `fake/penjing-tray`).

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// What `penjing-tray --probe` found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Avail {
    Checking,
    Yes,
    /// The desktop shows no icons in its top bar (stock GNOME without the AppIndicator extension).
    NoTopBar,
    NotInstalled,
    NoBus,
}

impl Avail {
    /// Why the setting cannot be used, in a sentence; None when it can.
    pub fn why_not(self) -> Option<&'static str> {
        match self {
            Avail::Yes => None,
            Avail::Checking => Some("Looking whether your desktop shows icons in its top bar."),
            Avail::NoTopBar => Some(
                "Your desktop shows no icons in its top bar, so closing the window quits Penjing. On GNOME, the AppIndicator extension adds them.",
            ),
            Avail::NotInstalled => Some("penjing-tray is not installed, so closing the window quits Penjing."),
            Avail::NoBus => {
                Some("This session has no message bus for a top bar icon, so closing the window quits Penjing.")
            }
        }
    }
}

/// `penjing-tray`: PENJING_TRAY_BIN, next to this window, the source checkout's build folder, then PATH.
pub fn program() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("PENJING_TRAY_BIN").filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(p)).filter(|p| p.is_file());
    }
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let mut tries = vec![dir.join("penjing-tray")];
    // ui-cui-rs/target/release/penjing-cui -> target/release/penjing-tray
    if let (Some(profile), Some(checkout)) =
        (dir.file_name(), dir.parent().and_then(Path::parent).and_then(Path::parent))
    {
        tries.push(checkout.join("target").join(profile).join("penjing-tray"));
    }
    if let Some(p) = tries.into_iter().find(|p| p.is_file()) {
        return Some(p);
    }
    std::env::var_os("PATH")
        .and_then(|p| std::env::split_paths(&p).map(|d| d.join("penjing-tray")).find(|c| c.is_file()))
}

/// Asks `penjing-tray --probe`. Blocks for a moment: call it off the UI thread.
pub fn probe() -> Avail {
    let Some(p) = program() else { return Avail::NotInstalled };
    match Command::new(p)
        .arg("--probe")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.code())
    {
        Ok(Some(0)) => Avail::Yes,
        Ok(Some(2)) => Avail::NoTopBar,
        Ok(_) => Avail::NoBus,
        Err(_) => Avail::NotInstalled,
    }
}

/// Starts the icon (it ends at once when one runs already). Its own process group, so it outlives the window.
pub fn start() {
    let Some(p) = program() else { return };
    let mut c = Command::new(p);
    if let Ok(engine) = std::env::var("PENJING_BIN")
        && engine.contains('/')
    {
        c.env("PENJING_BIN", engine);
    }
    use std::os::unix::process::CommandExt;
    c.process_group(0).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    if let Ok(mut child) = c.spawn() {
        let _ = std::thread::Builder::new().name("tray".into()).spawn(move || child.wait());
    }
}

/// Asks a running icon to quit (none running is fine).
pub fn stop() {
    let Some(p) = program() else { return };
    let _ = std::thread::Builder::new().name("tray-quit".into()).spawn(move || {
        let _ = Command::new(p).arg("--quit").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    });
}

// ---- starting at login ----------------------------------------------------------------------------------------

const AUTOSTART: &str = "app.penjing.Tray.desktop";

fn autostart_path() -> Option<PathBuf> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(config.join("autostart").join(AUTOSTART))
}

/// A path as one argument of a desktop entry's Exec line: quoted, with ", `, $ and \ escaped, and % doubled (a
/// single % starts a field code).
pub fn exec_arg(p: &Path) -> String {
    let mut s = String::from("\"");
    for c in p.to_string_lossy().chars() {
        if matches!(c, '"' | '`' | '$' | '\\') {
            s.push('\\');
        }
        s.push(c);
    }
    s.push('"');
    // Within the key's value, a backslash is itself escaped once more.
    s.replace('\\', "\\\\").replace('%', "%%")
}

/// A path as a plain string value (TryExec): only the backslash is escaped.
fn string_value(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "\\\\")
}

/// The login entry for `tray`: hidden from menus, the icon only, which waits a little for the top bar. TryExec:
/// once the program is gone (a package removed), the desktop skips the entry instead of failing at each login.
pub fn autostart_entry(tray: &Path) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=Penjing in the top bar\nComment=Shows when updates are waiting\nTryExec={}\nExec={} --login\nIcon=app.penjing.Penjing\nNoDisplay=true\nTerminal=false\nX-GNOME-Autostart-enabled=true\n",
        string_value(tray),
        exec_arg(tray)
    )
}

pub fn login_on() -> bool {
    autostart_path().is_some_and(|p| p.is_file())
}

/// Writes the login entry (on) or removes it (off).
pub fn set_login(on: bool) -> Result<(), String> {
    let path = autostart_path().ok_or("no home folder")?;
    if !on {
        return match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        };
    }
    let tray = program().ok_or("penjing-tray is not installed")?;
    let tray = std::fs::canonicalize(&tray).unwrap_or(tray);
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("desktop.tmp");
    std::fs::write(&tmp, autostart_entry(&tray)).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_login_entry_quotes_its_path() {
        let e = autostart_entry(Path::new("/usr/bin/penjing-tray"));
        assert!(e.contains("\nExec=\"/usr/bin/penjing-tray\" --login\n"), "{e}");
        assert!(e.contains("NoDisplay=true"));
        assert!(e.contains("\nTryExec=/usr/bin/penjing-tray\n"), "{e}");
        assert_eq!(exec_arg(Path::new("/home/a b/$x")), r#""/home/a b/\\$x""#);
        assert_eq!(exec_arg(Path::new("/opt/100%/penjing-tray")), r#""/opt/100%%/penjing-tray""#);
    }

    #[test]
    fn each_reason_is_a_sentence() {
        for a in [Avail::Checking, Avail::NoTopBar, Avail::NotInstalled, Avail::NoBus] {
            let w = a.why_not().unwrap();
            assert!(w.ends_with('.') && w.len() < 140, "{w}");
        }
        assert_eq!(Avail::Yes.why_not(), None);
    }
}
