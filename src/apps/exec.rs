//! Starting other programs the one safe way: curl over https only, output in English, installs through PackageKit.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub(crate) fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

/// penjing's state folder for this plugin: PENJING_STATE (set by penjing), else the very folder penjing would set, for
/// what the engine does itself (going back, saving an app): with XDG_STATE_HOME set they were two (review 22.12.2026).
/// Never /tmp, where another user can guess the path and get there first (review 16.11.2026).
pub(super) fn state_dir() -> PathBuf {
    std::env::var_os("PENJING_STATE")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| crate::paths::state_home().map(|s| s.join("penjing/github-release")))
        .unwrap_or_else(|| home().join(".local/state/penjing/github-release"))
}

/// A new folder only this user can enter, mkdtemp-style: made fresh (an existing one is never reused)
/// under `parent`, with an unguessable name and mode 700.
pub(crate) fn private_dir(parent: &Path, prefix: &str) -> Result<PathBuf, String> {
    use std::hash::{BuildHasher, Hasher};
    use std::os::unix::fs::DirBuilderExt;
    std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    for _ in 0..16 {
        // RandomState is seeded from the OS's random source: good enough for a name nobody can guess.
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
        let p = parent.join(format!("{prefix}{:016x}", h.finish()));
        match std::fs::DirBuilder::new().mode(0o700).create(&p) {
            Ok(()) => return Ok(p),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("{}: {e}", p.display())),
        }
    }
    Err(format!("could not make a private folder in {}", parent.display()))
}

/// The package files this system installs itself: ".deb" on Ubuntu, Debian and their family, ".rpm" on Fedora and
/// openSUSE. None on Arch and wherever else neither is the system's own.
pub(super) fn native_package() -> Option<&'static str> {
    use crate::plugin::on_path;
    if on_path("apt-get") {
        Some("deb")
    } else if ["dnf5", "dnf", "zypper"].iter().any(|p| on_path(p)) {
        Some("rpm")
    } else if on_path("pacman") {
        None // rpm can be there as a tool; the system does not know what it installs
    } else {
        on_path("rpm").then_some("rpm")
    }
}

/// Why a file of `kind` ("rpm", "deb") is no use on this system; None when it is, and for every other kind.
pub(super) fn wrong_package(kind: &str) -> Option<String> {
    if !matches!(kind, "rpm" | "deb") || native_package() == Some(kind) {
        return None;
    }
    Some(match native_package() {
        Some(own) => {
            format!("it comes as {} .{kind}, and this system uses .{own}", if kind == "rpm" { "an" } else { "a" })
        }
        None => format!("it comes as a .{kind}, and this system installs neither .rpm nor .deb files"),
    })
}

/// An installed .deb's upstream version: "1:15.1.0-1ubuntu2" -> "15.1.0". The epoch and the Debian revision
/// (after the last "-") would read as a pre-release when compared with a release tag.
pub(super) fn deb_version(pkg: &str) -> Option<String> {
    // A package removed without --purge keeps its settings and its line in dpkg's list, with the old version.
    let v = run_text("dpkg-query", &["-W", "-f", "${db:Status-Status} ${Version}\n", "--", pkg])?;
    let v = v.lines().find_map(|l| l.strip_prefix("installed "))?.trim();
    let v = v.split_once(':').map_or(v, |x| x.1);
    let v = v.rsplit_once('-').map_or(v, |x| x.0);
    (!v.is_empty()).then(|| v.to_string())
}

/// The address check's proxy (netguard.rs), once a suggestion's link is being looked at in this process.
pub(super) static GUARD: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// From now on, every curl of this process goes through the address check: for a link an agent chose.
pub(crate) fn guard_network(proxy: String) {
    let _ = GUARD.set(proxy);
}

/// Every curl here speaks https only, also after a redirect: a plain-http hop could swap the file.
pub(crate) fn cmd(prog: &str) -> Command {
    let mut c = Command::new(prog);
    if prog == "curl" {
        if let Some(p) = GUARD.get() {
            // -q first: no ~/.curlrc, which could name another proxy or none. An empty --noproxy overrides
            // NO_PROXY, which would let a matching host go around the check. A page or feed over 5 MB is not one.
            c.args(["-q", "--proxy", p, "--noproxy", "", "--max-filesize", "5M"])
                .env_remove("NO_PROXY")
                .env_remove("no_proxy");
        }
        // -g: a link is one address. Without it, curl reads [1-1000] or {a,b} in a link as many addresses.
        c.args(["-g", "--proto", "=https", "--proto-redir", "=https"]);
    }
    // Their output is read by its English words ("signatures OK", "Version:"). As a plugin this process has that
    // already (plugin.rs); `penjing add` and Save run here with the user's own language.
    c.env("LC_ALL", "C.UTF-8").env_remove("LANGUAGE");
    c
}

pub(crate) fn run_text(prog: &str, args: &[&str]) -> Option<String> {
    let o = cmd(prog).args(args).stderr(Stdio::null()).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

pub(super) fn gpg(home: &Path, args: &[&str]) -> Result<(), String> {
    let st = Command::new("gpg")
        .args(args)
        .env("GNUPGHOME", home)
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("gpg: {e}"))?;
    st.success().then_some(()).ok_or_else(|| format!("gpg {} failed", args.join(" ")))
}

pub(super) fn sh_quiet(prog: &str, args: &[&str]) -> Result<(), String> {
    let st = cmd(prog)
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("{prog}: {e}"))?;
    if st.success() {
        return Ok(());
    }
    // A download in plain words: which address, and whether the server answered.
    if prog == "curl"
        && let Some(url) = args.iter().rev().find(|a| a.starts_with("https://") || a.starts_with("http://"))
    {
        return Err(format!("could not download {url}: {}", curl_why(st.code())));
    }
    Err(format!("{prog} {} exited with {st}", args.join(" ")))
}

/// curl's exit code in plain words.
fn curl_why(code: Option<i32>) -> &'static str {
    match code {
        Some(22) => "the server answered with an error; the file may have moved",
        Some(5 | 6) => "the name could not be looked up; check the connection",
        Some(7) => "no connection to the server",
        Some(28) => "the server did not answer in time",
        Some(35 | 51 | 58 | 60) => "the secure connection failed",
        _ => "the download failed",
    }
}

pub(super) fn sh(prog: &str, args: &[&str]) -> Result<(), String> {
    let st =
        cmd(prog).args(args).stdout(Stdio::from(std::io::stderr())).status().map_err(|e| format!("{prog}: {e}"))?;
    st.success().then_some(()).ok_or_else(|| format!("{prog} {} exited with {st}", args.join(" ")))
}

/// `sh`, and the last line the program wrote on stdout. Its stdout still reaches the user as it comes; its stderr stays
/// theirs, so progress bars keep their terminal.
pub(super) fn sh_last_line(prog: &str, args: &[&str]) -> Result<(std::process::ExitStatus, String), String> {
    use std::io::{Read, Write};
    use std::sync::{Arc, Mutex, PoisonError, mpsc};
    let mut child = cmd(prog).args(args).stdout(Stdio::piped()).spawn().map_err(|e| format!("{prog}: {e}"))?;
    let tail = Arc::new(Mutex::new(Vec::<u8>::new()));
    let (ended, end) = mpsc::channel::<()>();
    if let Some(mut out) = child.stdout.take() {
        let tail = tail.clone();
        std::thread::spawn(move || {
            let mut buf = [0; 4096];
            while let Ok(n @ 1..) = out.read(&mut buf) {
                let _ = std::io::stderr().write_all(&buf[..n]);
                let mut t = tail.lock().unwrap_or_else(PoisonError::into_inner);
                t.extend_from_slice(&buf[..n]);
                let extra = t.len().saturating_sub(4096);
                t.drain(..extra);
            }
            drop(ended);
        });
    }
    let st = child.wait().map_err(|e| format!("{prog}: {e}"))?;
    // The rest of what it wrote. Not for ever: something it left running may keep the pipe open.
    let _ = end.recv_timeout(std::time::Duration::from_secs(2));
    let t = tail.lock().unwrap_or_else(PoisonError::into_inner);
    let text = String::from_utf8_lossy(&t);
    Ok((st, text.lines().rev().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default().to_string()))
}

/// `pkcon ARGS...` for an install that may need the password, through plugins/system/pkcon_ask.py: no -y
/// (which forbids the password dialog), its "Proceed?" answered in a pseudo-terminal. KDE VM, 17.11.2026.
pub(crate) fn pkcon_ask(args: &[&str]) -> Result<std::process::ExitStatus, String> {
    let helper = crate::plugin::find("system")
        .ok()
        .and_then(|p| p.dir().map(|d| d.join("pkcon_ask.py")))
        .filter(|p| p.is_file())
        .ok_or("plugins/system/pkcon_ask.py is missing")?;
    Command::new("python3")
        .arg(helper)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::from(std::io::stderr()))
        .status()
        .map_err(|e| format!("pkcon: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_dirs_are_fresh_and_closed() {
        use std::os::unix::fs::PermissionsExt;
        let t = std::env::temp_dir().join(format!("penjing-private-{}", std::process::id()));
        let a = private_dir(&t, "apt-x-").unwrap();
        let b = private_dir(&t, "apt-x-").unwrap();
        assert_ne!(a, b);
        assert_eq!(std::fs::metadata(&a).unwrap().permissions().mode() & 0o777, 0o700);
        let _ = std::fs::remove_dir_all(&t);
    }
}
