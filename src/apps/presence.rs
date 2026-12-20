//! What is on this computer: an app's installed version, whether it is open, and what its files say about it.

use super::exec::{deb_version, run_text};
use super::manifest::{Manifest, expand};
use serde_json::Value;
use std::path::Path;
use std::process::{Command, Stdio};

/// Whether the app a manifest describes is on this machine: generous, so an installed app whose version
/// cannot be read still counts.
pub(super) fn present(m: &Manifest) -> bool {
    installed(m).is_some()
        || m.install.path.as_deref().is_some_and(|p| expand(p).exists())
        || m.install.rpm.as_deref().is_some_and(|r| run_text("rpm", &["-q", r]).is_some())
        || m.install.deb.as_deref().is_some_and(|d| deb_version(d).is_some())
        || m.install.flatpak.as_deref().is_some_and(|f| run_text("flatpak", &["info", f]).is_some())
}

/// The version in an Electron app.asar: a 16-byte header, a JSON index, then the files.
fn asar_version(path: &Path) -> Option<String> {
    asar_package(path)?["version"].as_str().map(String::from)
}

/// Far above any real app's: VS Code's index is about 3 MB.
const ASAR_INDEX_MAX: usize = 64 << 20;

const ASAR_PACKAGE_MAX: usize = 4 << 20;

/// The package.json in an app.asar.
fn asar_package(path: &Path) -> Option<Value> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let mut head = [0u8; 16];
    f.read_exact(&mut head).ok()?;
    let jlen = u32::from_le_bytes(head[12..16].try_into().ok()?) as usize;
    // Sizes from the file itself: a damaged one may not ask for gigabytes of memory.
    if jlen > ASAR_INDEX_MAX {
        return None;
    }
    let mut index = vec![0u8; jlen];
    f.read_exact(&mut index).ok()?;
    let index: Value = serde_json::from_slice(&index).ok()?;
    let base = 16 + jlen;
    let base = base + (4 - base % 4) % 4;
    let node = &index["files"]["package.json"];
    let off: u64 = node["offset"].as_str()?.parse().ok()?;
    let size = usize::try_from(node["size"].as_u64()?).ok().filter(|s| *s <= ASAR_PACKAGE_MAX)?;
    f.seek(SeekFrom::Start((base as u64).checked_add(off)?)).ok()?;
    let mut pj = vec![0u8; size];
    f.read_exact(&mut pj).ok()?;
    serde_json::from_slice(&pj).ok()
}

/// The name an Electron app's windows carry (Wayland app ID, X11 class), by Electron's own rule: package.json's
/// `desktopName` without ".desktop", else `productName`, else `name`. None for any other app. The desktop matches
/// a running window to its menu entry by it; without a match the dock shows the app a second time, with a plain icon
/// (Antigravity 2.42.0 set desktopName "antigravity-app.desktop", 19.12.2026).
pub(super) fn window_name(program: &Path) -> Option<String> {
    let pj = asar_package(&program.parent()?.join("resources/app.asar"))?;
    let text = |k: &str| pj[k].as_str().map(str::trim).filter(|v| !v.is_empty());
    let name = text("desktopName")
        .map(|d| d.strip_suffix(".desktop").unwrap_or(d))
        .or_else(|| text("productName"))
        .or_else(|| text("name"))?;
    // It goes into a desktop entry and a sentence: one plain line, or nothing.
    (!name.is_empty() && name.len() <= 200 && !name.contains(|c: char| c.is_control() || c == '\\'))
        .then(|| name.to_string())
}

pub(super) fn installed(m: &Manifest) -> Option<String> {
    if let Some(a) = &m.install.version_asar {
        return asar_version(&expand(a));
    }
    // A file penjing writes after each install: AppImages, and tars or binaries with no version inside.
    if let Some(vf) = &m.install.version_file {
        return std::fs::read_to_string(expand(vf)).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    }
    // A command that prints the version, last word counts: binaries, and updater apps whose updater prints none.
    if let Some(vc) = &m.install.version_cmd {
        let mut p = vc.split_whitespace().map(|a| expand(a).to_string_lossy().into_owned());
        let prog = p.next()?;
        let args: Vec<String> = p.collect();
        return run_text(&prog, &args.iter().map(String::as_str).collect::<Vec<_>>())?
            .split_whitespace()
            .last()
            .map(String::from);
    }
    match m.install.kind.as_str() {
        "rpm" => run_text("rpm", &["-q", "--qf", "%{VERSION}", m.install.rpm.as_deref()?]).filter(|v| !v.is_empty()),
        "deb" => deb_version(m.install.deb.as_deref()?),
        "flatpak-bundle" => {
            // The user's own install first: penjing installs bundles there (see update_one).
            let id = m.install.flatpak.as_deref()?;
            let info = run_text("flatpak", &["info", "--user", id])
                .or_else(|| run_text("flatpak", &["info", "--system", id]))?;
            info.lines().find_map(|l| l.trim().strip_prefix("Version:").map(|v| v.trim().to_string()))
        }
        _ => None,
    }
}

/// An updater's `--check`: (installed, newest, update available).
pub(super) fn updater_check(cmd: &str) -> Result<(Option<String>, Option<String>, bool), String> {
    let mut parts = cmd.split_whitespace();
    let prog = parts.next().ok_or("empty source.updater")?;
    let mut args: Vec<&str> = parts.collect();
    args.push("--check");
    let out = run_text(prog, &args).ok_or_else(|| format!("`{cmd} --check` failed"))?;
    let field = |names: &[&str]| {
        out.lines().find_map(|l| names.iter().find_map(|n| l.strip_prefix(n)).map(|v| v.trim().to_string()))
    };
    Ok((field(&["installed:"]), field(&["newest:", "available:"]), out.contains("Update available")))
}

/// The installed version an updater app shows: its `installed:` line, else `install.version_cmd` or
/// `version_file`, else "version unknown" rather than a blank (some updaters print none).
pub(super) fn updater_version(m: &Manifest, said: Option<String>) -> String {
    said.or_else(|| installed(m)).unwrap_or_else(|| "version unknown".into())
}

/// A process name as the kernel keeps it (its first 15 bytes), and whether it was cut.
fn comm_name(p: &str) -> (&str, bool) {
    let mut end = p.len().min(15);
    while !p.is_char_boundary(end) {
        end -= 1;
    }
    (&p[..end], end < p.len())
}

pub(super) fn running(m: &Manifest) -> bool {
    if m.process_match
        .iter()
        .any(|p| Command::new("pgrep").args(["-f", p]).stdout(Stdio::null()).status().is_ok_and(|s| s.success()))
    {
        return true;
    }
    m.process.iter().any(|p| {
        // The kernel keeps only the first 15 characters of a process name, and pgrep -x with a longer one matches
        // nothing (laeticias-corner, 16): look for the short name, then check the program's full name.
        let (short, long) = comm_name(p);
        let pids = run_text("pgrep", &["-x", short]).unwrap_or_default();
        pids.split_whitespace().any(|pid| {
            let cmd = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
            let args: Vec<String> = cmd.split(|b| *b == 0).map(|a| String::from_utf8_lossy(a).into_owned()).collect();
            let named =
                !long || args.first().and_then(|a| a.rsplit('/').next()).is_some_and(|a| a.starts_with(p.as_str()));
            named && !m.process_ignore.iter().any(|i| args.contains(i))
        })
    })
}

/// The app a manifest describes is on this machine, looked for without running anything the manifest names.
pub(super) fn on_disk(m: &Manifest) -> bool {
    m.install.path.as_deref().is_some_and(|p| expand(p).exists())
        || m.install.version_file.as_deref().is_some_and(|p| expand(p).exists())
        || m.install.rpm.as_deref().is_some_and(|r| run_text("rpm", &["-q", "--", r]).is_some())
        || m.install.deb.as_deref().is_some_and(|d| {
            run_text("dpkg-query", &["-W", "-f", "${Version}", "--", d]).is_some_and(|v| !v.trim().is_empty())
        })
        || m.install.flatpak.as_deref().is_some_and(|f| run_text("flatpak", &["info", "--", f]).is_some())
}

#[cfg(test)]
mod tests {
    use super::super::testing::Tmp;
    use super::*;

    #[test]
    fn a_long_process_name_is_looked_for_as_the_kernel_keeps_it() {
        assert_eq!(super::comm_name("laeticias-corner"), ("laeticias-corne", true));
        assert_eq!(super::comm_name("firefox"), ("firefox", false));
        assert_eq!(super::comm_name("abcdefghijklmno"), ("abcdefghijklmno", false));
    }

    #[test]
    fn a_damaged_archive_index_asks_for_no_memory() {
        let t = Tmp::new("asar");
        let mut b = vec![0u8; 16];
        b[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
        std::fs::write(t.0.join("a.asar"), &b).unwrap();
        assert!(asar_package(&t.0.join("a.asar")).is_none());
    }
}
