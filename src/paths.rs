//! Where penjing's own files are: its plugins, its app catalogue and its root helper's sources.
//!
//! An installed penjing (`make install`, default prefix `~/.local`) has them in `<prefix>/share/penjing`, found
//! next to the binary (`<prefix>/bin/penjing`), so any prefix works without rebuilding. A packaged penjing uses
//! `/usr/share/penjing` or `/usr/local/share/penjing`. Run from a source checkout (`target/release/penjing`), the
//! checkout itself is used, and only then: a binary copied elsewhere never reaches back into the folder it was
//! built in.

use std::path::{Path, PathBuf};

/// This program's path. After an update replaced the file while this one runs (an MCP server started before
/// `make install`), Linux names it "<path> (deleted)": the new file at <path> is the one to run then.
pub fn self_exe() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    if exe.exists() {
        return Some(exe);
    }
    let s = exe.to_str()?;
    s.strip_suffix(" (deleted)").map(PathBuf::from).filter(|p| p.is_file())
}

/// The folders that hold this penjing's data, only those that exist. Its own folder alone, when it has one: another
/// penjing on the computer (the package, next to a copy in ~/.local or a checkout) is another version, and its plugins
/// do not mix with this one's. Only a program that stands alone looks in the packages' places.
fn data_dirs() -> Vec<PathBuf> {
    match own_share().or_else(source_checkout) {
        Some(own) => vec![own],
        None => ["/usr/local/share/penjing", "/usr/share/penjing"]
            .map(PathBuf::from)
            .into_iter()
            .filter(|d| d.is_dir())
            .collect(),
    }
}

/// `<prefix>/share/penjing` next to `<prefix>/bin/penjing`: only in that layout, and only a folder of the user or root
/// that nobody else can write. A penjing copied to /tmp/x/ must not run plugins another user put in /tmp/share/penjing
/// (review, 18.11.2026).
fn own_share() -> Option<PathBuf> {
    let exe = self_exe()?.canonicalize().ok()?;
    let bin = exe.parent().filter(|b| b.file_name().is_some_and(|n| n == "bin"))?;
    let share = bin.parent()?.join("share/penjing");
    (trusted(&share) && share.parent().is_some_and(trusted)).then_some(share)
}

/// Owned by this user or root, not writable by others, and writable by its group only when that group is the
/// user's own private group (Ubuntu and Debian make folders group-writable for it: umask 002; VM test,
/// 18.11.2026).
fn trusted(p: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    // SAFETY: getuid and getgid cannot fail.
    let (me, my_group) = unsafe { (libc_getuid(), libc_getgid()) };
    std::fs::metadata(p).is_ok_and(|m| {
        let owner_ok = m.uid() == me || m.uid() == 0;
        let others_cannot_write = m.mode() & 0o002 == 0;
        // A private group carries the user's id by convention (user 1000, group 1000) and has no other members.
        let group_ok = m.mode() & 0o020 == 0 || (m.gid() == my_group && my_group == me && m.uid() == me);
        owner_ok && others_cannot_write && group_ok
    })
}

unsafe extern "C" {
    #[link_name = "getuid"]
    fn libc_getuid() -> u32;
    #[link_name = "getgid"]
    fn libc_getgid() -> u32;
}

/// `$XDG_CONFIG_HOME` when it is an absolute path, else `~/.config`. An empty or relative value would make penjing
/// read its settings and app manifests from the current folder (review, 18.11.2026).
pub fn config_home() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
}

/// `$XDG_DATA_HOME` when it is an absolute path, else `~/.local/share`: where the Trash is.
pub fn data_home() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
}

/// `$XDG_STATE_HOME` when it is an absolute path, else `~/.local/state`: the history and the reminders' memory.
pub fn state_home() -> Option<PathBuf> {
    std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))
}

/// The source checkout, when this binary runs from its build folder (`<checkout>/target/...`).
fn source_checkout() -> Option<PathBuf> {
    let src = Path::new(env!("CARGO_MANIFEST_DIR"));
    let exe = self_exe()?.canonicalize().ok()?;
    let target = src.join("target").canonicalize().ok()?;
    exe.starts_with(&target).then(|| src.to_path_buf())
}

/// `<data dir>/<name>` for each data folder that has it.
pub fn under(name: &str) -> Vec<PathBuf> {
    data_dirs().into_iter().map(|d| d.join(name)).filter(|d| d.exists()).collect()
}

/// The command that installs the root helper from the files this penjing has.
pub fn helper_install_cmd() -> String {
    match under("helper/install.sh").into_iter().next() {
        Some(p) => format!("sudo {}", p.display()),
        None => "sudo <penjing's share folder>/helper/install.sh (see the README)".into(),
    }
}
