//! What the window asks of the desktop: one window per user (a second `penjing-cui`, Files' "Open With" among
//! them, hands its link or file to the first window and leaves), a file chooser that does not block the window,
//! and showing a file selected in its folder.
//!
//! Nothing here goes through a shell: every path and link is one argument.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::cui;

/// The window's X11 id, set at its first frame, for the listener thread to raise it.
pub static WINDOW: AtomicU64 = AtomicU64::new(0);

/// What a start asks of the window: to show itself, to open a link or file in Add an app, or to show a section
/// (`penjing-cui --page=updates`, from the top bar icon).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    Show,
    Open(String),
    Page(String),
}

impl Request {
    /// From the command line: `--page=NAME`, a link or file, or nothing.
    pub fn from_arg(arg: Option<&str>) -> Request {
        match arg {
            Some(a) if a.starts_with("--page=") => {
                a.strip_prefix("--page=").filter(|p| page_name(p)).map_or(Request::Show, |p| Request::Page(p.into()))
            }
            Some(a) if !a.is_empty() && !a.starts_with('-') => Request::Open(normalize_arg(a)),
            _ => Request::Show,
        }
    }
}

/// A section's name as the window knows them: a few lowercase letters, nothing else travels.
fn page_name(p: &str) -> bool {
    !p.is_empty() && p.len() <= 20 && p.bytes().all(|b| b.is_ascii_lowercase())
}

/// What later starts asked for. Also the socket this window answers on, so that closing removes that socket and
/// no other.
#[derive(Clone)]
pub struct Inbox {
    q: Arc<Mutex<Vec<Request>>>,
    sock: PathBuf,
    /// The socket file's device and inode, as bound.
    id: (u64, u64),
}

impl Inbox {
    pub fn take(&self) -> Vec<Request> {
        std::mem::take(&mut *self.q.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
    }

    /// Removes this window's socket when it closes: a start from then on opens a new window. A socket another
    /// window bound at the same path since is left alone.
    pub fn release(&self) {
        WINDOW.store(0, Ordering::Release);
        if std::fs::symlink_metadata(&self.sock).is_ok_and(|m| (m.dev(), m.ino()) == self.id) {
            let _ = std::fs::remove_file(&self.sock);
        }
    }
}

/// Set for the window a restart starts: the process id of the window it replaces.
const AFTER: &str = "PENJING_CUI_AFTER";

/// Starts a new window the way this one was started (the same program, arguments and environment) that waits
/// for this one to be gone, so that it does not hand its start to this window. The caller closes this window.
/// `again`: with the same arguments too, so a link it was started with is asked about again; else on Updates.
pub fn restart(again: bool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    // The file was replaced while this window ran (Penjing updated itself): Linux says "... (deleted)".
    let exe = match exe.to_str().and_then(|s| s.strip_suffix(" (deleted)")) {
        Some(p) => PathBuf::from(p),
        None => exe,
    };
    let mut child = Command::new(&exe)
        .args(std::env::args_os().skip(if again { 1 } else { usize::MAX }))
        .env(AFTER, std::process::id().to_string())
        .stdin(Stdio::null())
        .spawn()
        .map_err(|e| format!("{}: {e}", exe.display()))?;
    // The new window outlives this one; it is not waited for.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// A window a restart started waits here, before it looks for a window that is open, until the one it replaces has
/// ended (at most 15 seconds: a stuck window must not keep the new one away for ever).
pub fn wait_for_previous() {
    let Some(pid) = std::env::var(AFTER).ok().and_then(|s| s.parse::<u32>().ok()) else { return };
    let Some((ours, _)) = process_state("self") else { return };
    for _ in 0..300 {
        match process_state(&pid.to_string()) {
            Some((name, state)) if name == ours && state != 'Z' => std::thread::sleep(Duration::from_millis(50)),
            _ => return, // gone, a zombie that only waits to be reaped, or another program under a reused id
        }
    }
}

/// The program name and state letter of a process from /proc, or None when there is no such process.
fn process_state(pid: &str) -> Option<(String, char)> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let (open, close) = (stat.find('(')?, stat.rfind(')')?);
    let state = stat.get(close + 1..)?.trim_start().chars().next()?;
    Some((stat.get(open + 1..close)?.to_string(), state))
}

/// The longest message a later start may send.
const MAX_MSG: u64 = 8192;

/// One socket per user and engine: the fake engine of the screenshots never reaches the real window.
fn socket_path(engine_bin: &str) -> PathBuf {
    // A socket's path must fit in 108 bytes: a long runtime folder gives way to /tmp/penjing-cui-UID.
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && p.is_dir() && p.as_os_str().len() < 70);
    // SAFETY: getuid cannot fail.
    let dir = dir.unwrap_or_else(|| PathBuf::from(format!("/tmp/penjing-cui-{}", unsafe { libc::getuid() })));
    // The engine's real file, so that `penjing` found on PATH and the menu's full path are one window.
    let found = if engine_bin.contains('/') {
        Some(PathBuf::from(engine_bin))
    } else {
        std::env::var_os("PATH")
            .and_then(|p| std::env::split_paths(&p).map(|d| d.join(engine_bin)).find(|c| c.is_file()))
    };
    let key = found
        .and_then(|p| std::fs::canonicalize(p).ok())
        .map_or_else(|| engine_bin.to_string(), |p| p.to_string_lossy().into_owned());
    let mut h: u64 = 0xcbf29ce484222325; // FNV-1a
    for b in key.bytes() {
        h = (h ^ b as u64).wrapping_mul(0x100000001b3);
    }
    dir.join(format!("penjing-cui-{h:016x}.sock"))
}

/// A link stays a link; a file becomes an absolute path (the first window has another working folder); a
/// `file://` URI from Files becomes its path.
pub fn normalize_arg(arg: &str) -> String {
    if let Some(rest) = arg.strip_prefix("file://") {
        let path = rest.strip_prefix("localhost").unwrap_or(rest);
        if path.starts_with('/') {
            return percent_decode(path);
        }
    }
    if arg.contains("://") || arg.starts_with('/') {
        return arg.to_string();
    }
    match std::fs::canonicalize(arg) {
        Ok(p) => p.to_string_lossy().into_owned(),
        Err(_) => arg.to_string(),
    }
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let Some(v) = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(v);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn percent_encode_path(p: &str) -> String {
    let mut out = String::new();
    for &c in p.as_bytes() {
        if c.is_ascii_alphanumeric() || b"/-._~".contains(&c) {
            out.push(c as char);
        } else {
            out.push_str(&format!("%{c:02X}"));
        }
    }
    out
}

pub enum Start {
    /// This is the first window: later starts arrive in the inbox.
    First(Inbox),
    /// Another window took the message: this start ends here.
    Handed,
    /// No socket could be had (no private folder, a window that does not answer): a window of its own.
    Alone,
}

fn uid() -> u32 {
    // SAFETY: getuid cannot fail.
    unsafe { libc::getuid() }
}

/// A folder only this user can enter: owned by this user, no rights for anyone else, not a link.
fn private_dir(dir: &Path) -> bool {
    std::fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir() && m.uid() == uid() && m.mode() & 0o077 == 0)
}

/// Hands `arg` to a window already open for this engine, or becomes the window later starts reach. Everything
/// happens in a folder only this user can enter, under a lock, so two starts at once cannot both become first.
pub fn claim(engine_bin: &str, req: &Request) -> Start {
    claim_at(socket_path(engine_bin), req)
}

fn claim_at(path: PathBuf, req: &Request) -> Start {
    let Some(dir) = path.parent() else { return Start::Alone };
    if !dir.exists() {
        let _ = std::fs::DirBuilder::new().mode(0o700).create(dir);
    }
    // Before anything is sent: a folder someone else made first (in /tmp) could hold their socket.
    if !private_dir(dir) {
        return Start::Alone;
    }
    let lock_path = path.with_extension("lock");
    let Ok(lock) = std::fs::OpenOptions::new().create(true).append(true).mode(0o600).open(&lock_path) else {
        return Start::Alone;
    };
    // SAFETY: flock on a descriptor this function owns; it is released when `lock` is dropped.
    if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX) } != 0 {
        return Start::Alone;
    }
    if let Ok(mut s) = UnixStream::connect(&path) {
        if peer_uid(&s) != Some(uid()) {
            return Start::Alone;
        }
        let msg = match req {
            Request::Open(a) if !a.contains('\n') => format!("open\t{a}\n"),
            Request::Page(p) if page_name(p) => format!("page\t{p}\n"),
            _ => "show\n".to_string(),
        };
        let _ = s.set_read_timeout(Some(Duration::from_secs(3)));
        let _ = s.set_write_timeout(Some(Duration::from_secs(3)));
        let mut reply = String::new();
        if s.write_all(msg.as_bytes()).is_ok() && s.read_to_string(&mut reply).is_ok() && reply == "ok\n" {
            return Start::Handed;
        }
        return Start::Alone; // a window holds the socket but does not answer
    }
    // Nobody listens: a socket left by a window that crashed goes; anything else at that path is not ours.
    if let Ok(m) = std::fs::symlink_metadata(&path)
        && (!m.file_type().is_socket() || std::fs::remove_file(&path).is_err())
    {
        return Start::Alone;
    }
    let Ok(listener) = UnixListener::bind(&path) else { return Start::Alone };
    let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    let Ok(m) = std::fs::symlink_metadata(&path) else { return Start::Alone };
    let inbox = Inbox { q: Arc::default(), sock: path.clone(), id: (m.dev(), m.ino()) };
    let q = inbox.clone();
    let spawned = std::thread::Builder::new().name("penjing-inbox".into()).spawn(move || {
        for conn in listener.incoming().flatten() {
            serve(conn, &q);
        }
    });
    if spawned.is_err() {
        inbox.release();
        return Start::Alone;
    }
    drop(lock);
    Start::First(inbox)
}

fn serve(conn: UnixStream, q: &Inbox) {
    // Only this user's processes reach the socket (0600 in a 0700 folder); still, check the peer.
    if peer_uid(&conn) != Some(uid()) {
        return;
    }
    let _ = conn.set_read_timeout(Some(Duration::from_secs(3)));
    let mut line = String::new();
    if BufReader::new((&conn).take(MAX_MSG)).read_line(&mut line).is_err() {
        return;
    }
    // A message cut at MAX_MSG has no end of line: refused, not taken shortened.
    let Some(line) = line.strip_suffix('\n') else { return };
    let item = match line.split_once('\t') {
        Some(("open", a)) if !a.is_empty() => Request::Open(a.to_string()),
        Some(("page", p)) if page_name(p) => Request::Page(p.to_string()),
        _ if line == "show" => Request::Show,
        _ => return,
    };
    q.q.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(item);
    // Answer and hang up before raising: a slow X server must not make the caller give up and open a window.
    let _ = (&conn).write_all(b"ok\n");
    drop(conn);
    let w = WINDOW.load(Ordering::Acquire);
    if w != 0 {
        cui::os::x11_raise(w);
    }
}

fn peer_uid(s: &UnixStream) -> Option<u32> {
    let mut cred = libc::ucred { pid: 0, uid: 0, gid: 0 };
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: SO_PEERCRED writes a ucred into `cred`, whose size is passed in `len`.
    let r = unsafe {
        libc::getsockopt(
            s.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&mut cred as *mut libc::ucred).cast(),
            &mut len,
        )
    };
    (r == 0).then_some(cred.uid)
}

// ---- Choosing a file -------------------------------------------------------------------------------------------

/// A file chooser open beside the window: the desktop's own (the portal, so GNOME's, KDE's, or the one the user
/// set), else zenity, else kdialog. Its result: Ok(None) when cancelled; Err when no chooser could open.
pub struct Chooser {
    handle: JoinHandle<Result<Option<String>, String>>,
    /// The chooser process running now (0 between them), for `cancel`.
    pid: Arc<AtomicU32>,
}

impl Chooser {
    pub fn is_finished(&self) -> bool {
        self.handle.is_finished()
    }
    pub fn join(self) -> Result<Option<String>, String> {
        self.handle.join().unwrap_or_else(|_| Err("The file chooser stopped.".into()))
    }
    /// Closes the chooser (the dialog it was for closed). The portal's own dialog belongs to the portal: it closes
    /// when the request does, as its caller ends.
    pub fn cancel(&self) {
        let pid = self.pid.swap(0, Ordering::AcqRel);
        if pid > 1 {
            // SAFETY: a plain system call on a child this window started and has not reaped yet.
            unsafe { libc::kill(pid as libc::pid_t, libc::SIGTERM) };
        }
    }
}

pub fn choose_file(title: &str, filter_name: &str, patterns: &[&str], parent: u64) -> Chooser {
    let (title, filter_name) = (title.to_string(), filter_name.to_string());
    let patterns: Vec<String> = patterns.iter().map(std::string::ToString::to_string).collect();
    let pid = Arc::new(AtomicU32::new(0));
    let pid2 = pid.clone();
    let handle = std::thread::spawn(move || {
        let start = downloads_dir();
        let parent = if parent != 0 { format!("x11:{parent:x}") } else { String::new() };
        let mut portal = vec![title.clone(), filter_name.clone(), start.to_string_lossy().into_owned(), parent];
        portal.extend(patterns.iter().cloned());
        let portal_args: Vec<String> = ["-I", "-c", PORTAL_PY].into_iter().map(String::from).chain(portal).collect();
        match run_chooser(&pid2, "python3", &portal_args) {
            Some(Ok((0, out))) => return Ok(out.lines().next().filter(|l| !l.is_empty()).map(normalize_arg)),
            Some(Ok((1, _))) => return Ok(None), // cancelled in the portal's dialog
            _ => {}                              // no portal, no Python GLib: another chooser
        }
        let mut dir = start.to_string_lossy().into_owned();
        dir.push('/');
        let globs = patterns.join(" ");
        let tries: [(&str, Vec<String>); 2] = [
            (
                "zenity",
                vec![
                    "--file-selection".into(),
                    format!("--title={title}"),
                    format!("--filename={dir}"),
                    format!("--file-filter={filter_name} | {globs}"),
                ],
            ),
            (
                "kdialog",
                vec![
                    "--getopenfilename".into(),
                    dir.clone(),
                    format!("{globs}|{filter_name}"),
                    "--title".into(),
                    title.clone(),
                ],
            ),
        ];
        for (bin, args) in tries {
            match run_chooser(&pid2, bin, &args) {
                None => continue, // not installed
                Some(Ok((code, out))) => {
                    let p = out.trim_end_matches('\n').to_string();
                    return Ok((code == 0 && p.starts_with('/')).then_some(p));
                }
                Some(Err(e)) => return Err(format!("{bin}: {e}")),
            }
        }
        Err("No file chooser here: the desktop portal did not answer, and neither zenity nor kdialog is installed."
            .into())
    });
    Chooser { handle, pid }
}

/// Runs a chooser, its pid in `pid` while it runs. None when the program is not installed; else its exit code
/// (-1 when stopped by a signal) and what it printed.
fn run_chooser(pid: &AtomicU32, bin: &str, args: &[String]) -> Option<Result<(i32, String), String>> {
    let child = Command::new(bin).args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn();
    let child = match child {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(e) => return Some(Err(e.to_string())),
    };
    pid.store(child.id(), Ordering::Release);
    let out = child.wait_with_output();
    pid.store(0, Ordering::Release);
    Some(
        out.map(|o| (o.status.code().unwrap_or(-1), String::from_utf8_lossy(&o.stdout).into_owned()))
            .map_err(|e| e.to_string()),
    )
}

/// The portal's FileChooser.OpenFile, asked and answered on one D-Bus connection (the portal sends its Response
/// only to the connection that asked). Arguments: title, filter name, start folder, parent window, patterns.
/// Prints the chosen file's URI and exits 0; exits 1 when the dialog closed without a file; 3 when there is no
/// portal or no GLib (then another chooser is tried).
const PORTAL_PY: &str = r#"
import os, sys
try:
    from gi.repository import Gio, GLib
except Exception:
    sys.exit(3)
title, fname, start, parent, *globs = sys.argv[1:]
try:
    bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
except Exception:
    sys.exit(3)
token = "penjing%d" % os.getpid()
path = "/org/freedesktop/portal/desktop/request/%s/%s" % (bus.get_unique_name()[1:].replace(".", "_"), token)
loop = GLib.MainLoop()
res = {}
def got(conn, sender, obj, iface, sig, params):
    code, results = params.unpack()
    res["code"] = code
    res["uris"] = results.get("uris", [])
    loop.quit()
bus.signal_subscribe(None, "org.freedesktop.portal.Request", "Response", path, None, Gio.DBusSignalFlags.NONE, got)
opts = {
    "handle_token": GLib.Variant("s", token),
    "modal": GLib.Variant("b", True),
    "filters": GLib.Variant("a(sa(us))", [(fname, [(0, g) for g in globs])]),
    "current_folder": GLib.Variant("ay", start.encode() + b"\0"),
}
try:
    bus.call_sync("org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop", "org.freedesktop.portal.FileChooser",
                  "OpenFile", GLib.Variant("(ssa{sv})", (parent, title, opts)), GLib.VariantType("(o)"),
                  Gio.DBusCallFlags.NONE, 10000, None)
except Exception:
    sys.exit(3)
loop.run()
if res.get("code") == 0 and res.get("uris"):
    print(res["uris"][0])
    sys.exit(0)
sys.exit(1)  # 1 cancelled, 2 closed another way (Escape in GTK's): both mean no file, and no second chooser
"#;

fn downloads_dir() -> PathBuf {
    let home = PathBuf::from(crate::util::home_dir());
    // xdg-user-dir knows a renamed Downloads (Downloads in another language).
    if let Ok(o) = Command::new("xdg-user-dir").arg("DOWNLOAD").stderr(Stdio::null()).output() {
        let p = PathBuf::from(String::from_utf8_lossy(&o.stdout).trim());
        if p.is_absolute() && p.is_dir() && p != home {
            return p;
        }
    }
    let d = home.join("Downloads");
    if d.is_dir() { d } else { home }
}

/// GVariant text for a string: single quotes, with `\` and `'` escaped.
fn gv_str(s: &str) -> String {
    let mut out = String::from("'");
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('\'');
    out
}

// ---- More info ------------------------------------------------------------------------------------------------

/// What can be part of `appstream://ID`: letters, digits, `.`, `_`, `-` (never an option to a program).
fn plain_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 255
        && !s.starts_with(['-', '.'])
        && s.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
}

/// Opens an app's page in the desktop's software centre (`appstream://ID`: GNOME Software, KDE Discover), when
/// one is set up for such links; else its homepage in the browser. Off the UI thread.
pub fn more_info(appstream: Option<String>, homepage: Option<String>) {
    let app = appstream.filter(|a| plain_id(a));
    let web = homepage.filter(|h| h.starts_with("https://") && !h.chars().any(|c| c.is_whitespace() || c.is_control()));
    std::thread::spawn(move || {
        let open = |target: &str| {
            Command::new("xdg-open")
                .arg(target)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
        };
        if let Some(id) = &app
            && software_centre()
            && open(&format!("appstream://{id}"))
        {
            return;
        }
        if let Some(url) = &web {
            open(url);
        }
    });
}

/// A program is set up to open `appstream://` links (GNOME Software and Discover are, when installed).
fn software_centre() -> bool {
    Command::new("xdg-mime")
        .args(["query", "default", "x-scheme-handler/appstream"])
        .stderr(Stdio::null())
        .output()
        .is_ok_and(|o| o.status.success() && !String::from_utf8_lossy(&o.stdout).trim().is_empty())
}

// ---- Show in folder --------------------------------------------------------------------------------------------

/// Opens the file manager at `path`'s folder with `path` selected (org.freedesktop.FileManager1, which Files,
/// Dolphin, Nemo and Caja offer); else opens the folder with `xdg-open`. A folder itself is opened. Off the UI
/// thread: a file manager that starts slowly cannot freeze the window.
/// Opens a file of the user's in the app their desktop has for it. The caller offers this only for kinds that are shown,
/// never for something that could run.
pub fn open_file(path: &str) {
    if !path.starts_with('/') || !Path::new(path).is_file() {
        return;
    }
    let p = path.to_string();
    std::thread::spawn(move || {
        let _ =
            Command::new("xdg-open").arg(&p).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    });
}

pub fn show_in_folder(path: &str) {
    if !path.starts_with('/') {
        return; // only absolute paths from the engine; never something a tool could read as an option
    }
    let p = path.to_string();
    std::thread::spawn(move || {
        let is_dir = Path::new(&p).is_dir();
        if !is_dir {
            let uri = format!("file://{}", percent_encode_path(&p));
            let ok = Command::new("gdbus")
                .args([
                    "call",
                    "--session",
                    "--dest",
                    "org.freedesktop.FileManager1",
                    "--object-path",
                    "/org/freedesktop/FileManager1",
                ])
                .args(["--method", "org.freedesktop.FileManager1.ShowItems", &format!("[{}]", gv_str(&uri)), ""])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success());
            if ok {
                return;
            }
        }
        let dir = if is_dir { p.as_str() } else { crate::util::dir_name(&p) };
        let _ =
            Command::new("xdg-open").arg(dir).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_restart_can_tell_a_running_window_from_a_gone_one() {
        let (name, state) = process_state("self").expect("this process is in /proc");
        assert!(!name.is_empty());
        assert!(matches!(state, 'R' | 'S' | 'D'), "{state}");
        assert_eq!(process_state(&std::process::id().to_string()).map(|p| p.0), Some(name));
        // A child that has ended and is not waited for yet is a zombie: not a window that is still there.
        let child = Command::new("true").spawn().unwrap();
        let pid = child.id().to_string();
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(process_state(&pid).map(|p| p.1), Some('Z'));
        drop(child);
        assert!(process_state("4294967295").is_none());
    }

    #[test]
    fn args_from_files_and_links() {
        assert_eq!(normalize_arg("file:///home/a/My%20App.rpm"), "/home/a/My App.rpm");
        assert_eq!(normalize_arg("file://localhost/tmp/x.deb"), "/tmp/x.deb");
        assert_eq!(normalize_arg("https://github.com/a/b"), "https://github.com/a/b");
        assert_eq!(normalize_arg("/abs/path.rpm"), "/abs/path.rpm");
        assert_eq!(percent_decode("a%2"), "a%2");
    }

    #[test]
    fn gvariant_text_is_quoted() {
        assert_eq!(gv_str("it's a\\b"), "'it\\'s a\\\\b'");
        assert_eq!(percent_encode_path("/a b/ü"), "/a%20b/%C3%BC");
    }

    #[test]
    fn a_page_comes_only_as_a_plain_name() {
        assert_eq!(Request::from_arg(Some("--page=updates")), Request::Page("updates".into()));
        assert_eq!(Request::from_arg(Some("--page=../x")), Request::Show);
        assert_eq!(Request::from_arg(Some("--page=")), Request::Show);
        assert_eq!(Request::from_arg(Some("--other")), Request::Show);
        assert_eq!(Request::from_arg(None), Request::Show);
        assert_eq!(Request::from_arg(Some("https://example.com/a")), Request::Open("https://example.com/a".into()));
    }

    #[test]
    fn a_second_start_reaches_the_first() {
        // Its own folder, named directly: no environment variable that other tests running at once might read.
        let tmp = std::env::temp_dir().join(format!("penjing-cui-test-{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o700)).unwrap();
        let sock = tmp.join("test.sock");
        let Start::First(inbox) = claim_at(sock.clone(), &Request::Show) else { panic!("no first window") };
        assert!(matches!(claim_at(sock.clone(), &Request::Open("/tmp/a.rpm".into())), Start::Handed));
        assert!(matches!(claim_at(sock.clone(), &Request::Show), Start::Handed));
        assert!(matches!(claim_at(sock.clone(), &Request::Page("updates".into())), Start::Handed));
        assert_eq!(
            inbox.take(),
            vec![Request::Open("/tmp/a.rpm".into()), Request::Show, Request::Page("updates".into())]
        );
        inbox.release();
        assert!(!sock.exists());
        // A socket left behind by a crash is taken over; the old window's release leaves the new socket alone.
        // The leftover is a socket file that never listened. A closed UnixListener would not do: a child another
        // test is starting at that moment holds a copy of its descriptor until it execs, so the connect below
        // reaches it, gets no answer, and the start goes Alone.
        drop(std::os::unix::net::UnixDatagram::bind(&sock).unwrap());
        let Start::First(second) = claim_at(sock.clone(), &Request::Show) else {
            panic!("the stale socket was not taken over")
        };
        inbox.release();
        assert!(sock.exists());
        second.release();
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
