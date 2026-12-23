//! What the window's Sources page says about each update source: its tool and version, where its updates come
//! from, and, when its tool is missing, whether penjing can set it up (`penjing setup-source ID`: the tool's
//! packages through PackageKit, with the password dialog). The facts per plugin are its plugin.toml's
//! `[source]` table (PLUGINS.md).

use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::plugin::{Plugin, on_path};

/// plugin.toml's `[source]`.
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(deny_unknown_fields)]
pub struct SourceInfo {
    /// The command whose `--version` is shown; "" for none. Default: the first of `needs`.
    pub tool: Option<String>,
    /// Only the first output line containing this is searched for the version (fwupdmgr prints its libraries').
    pub version_line: Option<String>,
    /// Where its updates come from, in words.
    pub from: Option<String>,
    /// What to install when the tool is missing, per package manager (dnf, apt, zypper).
    #[serde(default)]
    pub setup: HashMap<String, Vec<String>>,
    /// What to tell the user after setting it up (log out first, say).
    pub setup_note: Option<String>,
}

/// The first `1.2` or `1.2.3...` in `text`.
fn version_in(text: &str) -> Option<String> {
    text.split(|c: char| c.is_whitespace() || c == ',' || c == '(' || c == ')').find_map(|w| {
        // "2.66.1-1.fc45" gives 2.66.1: the leading digits and dots.
        let w = w.trim_start_matches('v');
        let lead: &str = &w[..w.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(w.len())];
        let lead = lead.trim_end_matches('.');
        let parts: Vec<&str> = lead.split('.').collect();
        (parts.len() >= 2 && parts.iter().all(|p| !p.is_empty())).then(|| lead.to_string())
    })
}

/// `tool --version`, at most a few seconds (a tool that asks a stuck daemon must not hold the page).
fn tool_version(tool: &str, line: Option<&str>) -> Option<String> {
    use std::io::Read;
    let mut child = Command::new(tool)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut out = child.stdout.take()?;
    // Read on a thread with a deadline: a tool that leaves a child holding its stdout, or prints without end,
    // must not hold the page (review, 17.11.2026). The first 64 KB are plenty for a version.
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = (&mut out).take(65536).read_to_end(&mut buf);
        let _ = tx.send(buf);
    });
    let got = rx.recv_timeout(Duration::from_secs(4));
    let _ = child.kill();
    let _ = child.wait();
    let text = String::from_utf8_lossy(&got.ok()?).into_owned();
    let pick = match line {
        Some(l) => text.lines().find(|x| x.contains(l))?.to_string(),
        None => text.lines().find(|x| version_in(x).is_some())?.to_string(),
    };
    version_in(&pick)
}

fn os_name() -> Option<String> {
    let t = std::fs::read_to_string("/etc/os-release").ok()?;
    let v = t.lines().find_map(|l| l.strip_prefix("PRETTY_NAME="))?.trim().trim_matches(['"', '\'']);
    // "Fedora Linux 45 (Forty Five)" and "Debian GNU/Linux 13 (trixie)": the name and number are enough.
    let v = v.split(" (").next().unwrap_or(v).trim();
    (!v.is_empty()).then(|| v.to_string())
}

/// The Flatpak remotes' titles, once each (a remote can be both system-wide and per user).
fn flatpak_remotes() -> Option<String> {
    let out = Command::new("flatpak").args(["remotes", "--columns=title,name"]).stderr(Stdio::null()).output().ok()?;
    let mut seen: Vec<String> = vec![];
    for l in String::from_utf8_lossy(&out.stdout).lines() {
        let mut cols = l.split('\t');
        let title = cols.next().unwrap_or("").trim();
        let name = cols.next().unwrap_or("").trim();
        let t = if title.is_empty() { name } else { title }.to_string();
        if !t.is_empty() && !seen.contains(&t) {
            seen.push(t);
        }
    }
    (!seen.is_empty()).then(|| seen.join(", "))
}

/// The package manager PackageKit drives here: dnf, apt or zypper (None elsewhere: Arch, or none).
fn package_manager() -> Option<String> {
    crate::repos::system().map(|s| s.pm)
}

/// Package names penjing passes to PackageKit: plain names only.
fn plain_package(p: &str) -> bool {
    !p.is_empty() && !p.starts_with('-') && p.chars().all(|c| c.is_ascii_alphanumeric() || "+._-".contains(c))
}

/// What `setup-source` would install here, if that is what the plugin lacks: every missing command must be
/// the source's tool or one of those packages (snap for snapd; jq for jq). A source skipped for something else
/// (cargo from rustup without curl) gets no Set up, which could not fix it (review, 17.11.2026).
fn setup_packages(p: &Plugin) -> Option<Vec<String>> {
    let pm = package_manager()?;
    let info = p.source.as_ref()?;
    let pkgs = info.setup.get(&pm)?.clone();
    if pkgs.is_empty() || !pkgs.iter().all(|x| plain_package(x)) || !on_path("pkcon|pkgcli") {
        return None;
    }
    let tool = info.tool.clone().filter(|t| !t.is_empty()).or_else(|| p.needs().first().cloned());
    let missing: Vec<&String> = p.needs().iter().filter(|n| !on_path(n)).collect();
    let covered = |n: &String| tool.as_ref() == Some(n) || pkgs.contains(n);
    (!missing.is_empty() && missing.iter().all(|n| covered(n))).then_some(pkgs)
}

/// The Sources page's facts for one plugin: added to `plugins --json`.
pub fn describe(p: &Plugin, usable: bool) -> Value {
    let info = p.source.clone().unwrap_or_default();
    let tool = match info.tool.as_deref() {
        Some("") => None,
        Some(t) => Some(t.to_string()),
        None if p.id == "system" => {
            package_manager().map(|pm| if pm == "dnf" && on_path("dnf5") { "dnf5".into() } else { pm })
        }
        None => p.needs().first().cloned(),
    };
    let version = tool.as_deref().filter(|t| on_path(t)).and_then(|t| tool_version(t, info.version_line.as_deref()));
    let from = match p.id.as_str() {
        "system" => os_name().map(|n| format!("{n} repositories, and the vendors' below")).or(info.from),
        "flatpak" if usable => flatpak_remotes().or(info.from),
        _ => info.from,
    };
    let setup = if usable { None } else { setup_packages(p) };
    json!({
        "tool": tool,
        "version": version,
        "from": from,
        "setup": setup,
        "setup_note": info.setup_note,
    })
}

/// `penjing setup-source ID`: installs what the plugin needs (plugin.toml `[source] setup`) through PackageKit,
/// with the password dialog, then checks that the plugin is usable.
pub fn setup(id: &str, yes: bool) -> Result<bool, String> {
    let p = crate::plugin::find(id)?;
    if p.usable().is_ok() {
        println!("{} is set up already.", p.name);
        return Ok(true);
    }
    let pkgs = setup_packages(&p).ok_or_else(|| match package_manager() {
        None => format!(
            "Penjing cannot set up {} on this system: it installs through PackageKit with dnf, apt or zypper.",
            p.name
        ),
        Some(pm) => format!("Penjing knows no {pm} package for {} (plugin.toml [source] setup).", p.name),
    })?;
    if !yes {
        use std::io::IsTerminal;
        if !std::io::stdin().is_terminal() {
            return Err("run with -y to install without asking".into());
        }
        eprint!("Install {} for {}? [y/N] ", pkgs.join(" "), p.name);
        let mut line = String::new();
        let _ = std::io::stdin().read_line(&mut line);
        if !matches!(line.trim(), "y" | "Y" | "yes") {
            println!("Nothing changed.");
            return Ok(false);
        }
    }
    // PackageKit's package lists can be days old ("Package not found", Fedora container, 17.11.2026).
    eprintln!("Refreshing the package lists ...");
    let _ = crate::apps::pkcon_ask(&["refresh"]);
    eprintln!("Installing {} (the password dialog asks) ...", pkgs.join(" "));
    let mut args = vec!["install"];
    args.extend(pkgs.iter().map(String::as_str));
    let installed_cleanly = crate::apps::pkcon_ask(&args).is_ok_and(|s| s.success());
    // Check after: pkcon's exit status is not proof either way.
    match p.usable() {
        Ok(()) => {
            println!("{} is set up: Penjing checks it from now on.", p.name);
            if !installed_cleanly {
                println!(
                    "The installer reported an error too (see above): if {} misbehaves, look there first.",
                    p.name
                );
            }
            if let Some(n) = p.source.as_ref().and_then(|s| s.setup_note.as_deref()) {
                println!("{n}");
            }
            Ok(true)
        }
        Err(why) => {
            println!("{} is still not usable after the install: {why}.", p.name);
            Ok(false)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_from_tool_output() {
        assert_eq!(version_in("Flatpak 1.18.4").as_deref(), Some("1.18.4"));
        assert_eq!(version_in("uv 0.12.17 (x86_64-unknown-linux-gnu)").as_deref(), Some("0.12.17"));
        assert_eq!(version_in("dnf5 version 5.4.8.0").as_deref(), Some("5.4.8.0"));
        assert_eq!(version_in("11.16.0").as_deref(), Some("11.16.0"));
        assert_eq!(version_in("runtime   org.freedesktop.fwupd         2.1.9").as_deref(), Some("2.1.9"));
        assert_eq!(version_in("snap    2.66.1-1.fc45").as_deref(), Some("2.66.1"));
        assert_eq!(version_in("libusb 1.0.30 and 7").as_deref(), Some("1.0.30"));
        assert_eq!(version_in("no version here"), None);
    }

    #[test]
    fn package_names_are_plain() {
        assert!(plain_package("snapd") && plain_package("nodejs-npm") && plain_package("g++"));
        assert!(!plain_package("-y") && !plain_package("a b") && !plain_package("x;rm") && !plain_package(""));
    }
}

#[cfg(test)]
mod probe_tests {
    #[test]
    fn a_tool_whose_child_holds_stdout_does_not_hang() {
        let dir = std::env::temp_dir().join(format!("penjing-probe-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let tool = dir.join("holder");
        std::fs::write(&tool, "#!/bin/sh\necho 'holder 3.2.1'\nsleep 30 &\nexit 0\n").unwrap();
        std::fs::set_permissions(&tool, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let t = std::time::Instant::now();
        let v = super::tool_version(&tool.to_string_lossy(), None);
        assert!(t.elapsed() < std::time::Duration::from_secs(6), "took {:?}", t.elapsed());
        assert!(v.is_none() || v.as_deref() == Some("3.2.1"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
