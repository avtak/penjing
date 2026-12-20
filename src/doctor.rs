//! `penjing doctor`: what a bug report needs, in one block to paste into an issue. It names no user, host or home
//! folder (the home folder shows as ~); error lines quote what the tools said, so the user reads it before pasting.

use crate::{config, history, paths, plugin};
use std::process::{Command, Stdio};

const HELPER: &str = "/usr/local/libexec/penjing-root";

/// The first line a command prints, if it runs.
fn first_line(prog: &str, args: &[&str]) -> Option<String> {
    let o = Command::new(prog).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    let out = String::from_utf8_lossy(&o.stdout);
    let l = out.lines().find(|l| !l.trim().is_empty())?.trim().to_string();
    Some(l)
}

fn os_name() -> String {
    std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|t| t.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=").map(|v| v.trim_matches('"').to_string())))
        .unwrap_or_else(|| "unknown".into())
}

fn env(k: &str) -> String {
    std::env::var(k).ok().filter(|v| !v.is_empty()).unwrap_or_else(|| "-".into())
}

fn sha256(path: &str) -> Option<String> {
    first_line("sha256sum", &[path]).and_then(|l| l.split_whitespace().next().map(String::from))
}

/// The root helper: missing, or installed and the same as (or different from) the one this penjing ships.
fn helper_state() -> String {
    let Ok(m) = std::fs::metadata(HELPER) else { return "not installed (optional)".into() };
    use std::os::unix::fs::MetadataExt;
    if m.uid() != 0 {
        return format!("{HELPER} is not owned by root: penjing will not use it");
    }
    let shipped = paths::under("helper/penjing-root").into_iter().find(|p| p.is_file());
    match (sha256(HELPER), shipped.and_then(|p| sha256(&p.to_string_lossy()))) {
        (Some(a), Some(b)) if a == b => "installed, the same as this version's".into(),
        (Some(_), Some(_)) => {
            format!("installed, but older or different from this version's: run {}", paths::helper_install_cmd())
        }
        _ => "installed (could not compare)".into(),
    }
}

/// `penjing helper [--json]`: whether the optional root helper is installed and current, and the command that
/// installs it (the window's welcome shows that command). Read-only.
pub fn helper(as_json: bool) -> Result<bool, String> {
    let v = helper_json();
    if as_json {
        println!("{v}");
    } else {
        println!("Root helper: {}", v["state"].as_str().unwrap_or("?"));
        if v["current"] != serde_json::json!(true) {
            println!("Install it with: {}", v["command"].as_str().unwrap_or("?"));
        }
    }
    Ok(true)
}

fn helper_json() -> serde_json::Value {
    let state = helper_state();
    let installed = state.starts_with("installed");
    let current = state.starts_with("installed, the same");
    serde_json::json!({ "installed": installed, "current": current, "state": state, "command": paths::helper_install_cmd() })
}

fn report() -> String {
    let mut r = String::new();
    let mut line = |k: &str, v: String| r.push_str(&format!("{k:<18} {v}\n"));
    line("penjing", env!("CARGO_PKG_VERSION").to_string());
    line("installed at", std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|_| "?".into()));
    line(
        "plugins from",
        paths::under("plugins")
            .into_iter()
            .find(|p| p.is_dir())
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "none found".into()),
    );
    line(
        "system",
        format!(
            "{}, kernel {}, {}",
            os_name(),
            first_line("uname", &["-r"]).unwrap_or_default(),
            std::env::consts::ARCH
        ),
    );
    line("desktop", format!("{} ({})", env("XDG_CURRENT_DESKTOP"), env("XDG_SESSION_TYPE")));
    line("language", env("LANG"));
    let groups = first_line("id", &["-Gn"]).unwrap_or_default();
    let admin = groups.split_whitespace().any(|g| matches!(g, "wheel" | "sudo" | "admin"));
    line(
        "admin account",
        if admin { "yes".into() } else { "no (password dialogs ask for an admin's password)".into() },
    );
    line("root helper", helper_state());
    let tools: [(&str, &[&str]); 10] = [
        ("pkcon", &["--version"]),
        ("pkgcli", &["--version"]),
        ("pkexec", &["--version"]),
        ("python3", &["--version"]),
        ("dnf", &["--version"]),
        ("apt", &["--version"]),
        ("zypper", &["--version"]),
        ("pacman", &["--version"]),
        ("flatpak", &["--version"]),
        ("snap", &["--version"]),
    ];
    for (t, args) in tools {
        if plugin::on_path(t) {
            let v = first_line(t, args).unwrap_or_else(|| "present".into());
            line(t, v.chars().take(80).collect());
        } else if matches!(t, "pkexec" | "python3") || (t == "pkcon" && !plugin::on_path("pkgcli")) {
            line(t, "MISSING (penjing needs it)".into());
        }
    }
    let cfg = config::load().unwrap_or_default();
    r.push_str("\nsources and sections:\n");
    match plugin::discover_all() {
        Ok((ps, _)) if ps.is_empty() => r.push_str("  none found\n"),
        Ok((ps, shadows)) => {
            for p in ps {
                let state = if cfg.disabled.contains(&p.id) {
                    "off".to_string()
                } else {
                    match p.usable() {
                        Ok(()) => "on".into(),
                        Err(w) => format!("skipped: {w}"),
                    }
                };
                r.push_str(&format!("  {:<18} {:<9} {state}\n", p.id, p.kind));
            }
            for s in shadows {
                r.push_str(&format!("  note: {}\n", s.text()));
            }
        }
        Err(e) => r.push_str(&format!("  could not list them: {e}\n")),
    }
    let failed: Vec<_> = history::read(200).into_iter().filter(|l| l["result"] != "done").take(5).collect();
    r.push_str(&format!(
        "\nlast changes that did not finish ({}):\n",
        if failed.is_empty() { "none" } else { "newest first" }
    ));
    for l in failed {
        let cmd: Vec<&str> = l["command"].as_array().into_iter().flatten().filter_map(|c| c.as_str()).take(4).collect();
        let err: String = l["error"].as_str().unwrap_or("").chars().take(200).collect();
        r.push_str(&format!(
            "  {}  {}  {}  {}\n",
            l["time"].as_str().unwrap_or("?"),
            l["result"].as_str().unwrap_or("?"),
            cmd.join(" "),
            err.replace('\n', " ")
        ));
    }
    // The home folder as ~, wherever it appears (paths, error lines).
    if let Ok(home) = std::env::var("HOME")
        && home.len() > 1
    {
        r = r.replace(&home, "~");
        // And the user's name on its own (an error line may say it).
        if let Some(user) = home.rsplit('/').next() {
            r = hide_word(&r, user, "USER");
        }
    }
    let host = std::fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default();
    // One that says nothing about the person (the installer's own) stays: "fedora" is also the system's name.
    let plain = ["localhost", "fedora", "ubuntu", "debian", "archlinux", "opensuse", "linux"];
    if !plain.contains(&host.trim().to_lowercase().as_str()) {
        r = hide_word(&r, host.trim(), "HOST");
    }
    r
}

/// `name` as a whole word becomes `with`: names may hold - _ and dots themselves ("anna-lena"), and "anna" is not
/// hidden inside "hosanna". Very short names, and ones the report itself is made of, stay.
fn hide_word(text: &str, name: &str, with: &str) -> String {
    if name.len() < 3 || matches!(name, "root" | "penjing") {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find(name) {
        let (before, after) = (&rest[..i], &rest[i + name.len()..]);
        let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
        let whole = edge(before.chars().next_back().or_else(|| out.chars().next_back())) && edge(after.chars().next());
        out.push_str(before);
        out.push_str(if whole { with } else { name });
        rest = after;
    }
    out + rest
}

/// `penjing doctor`.
pub fn run() -> Result<bool, String> {
    eprintln!(
        "Paste this into your bug report. It names no user, host or home folder; read it first, the last lines quote error messages.\n"
    );
    print!("{}", report());
    Ok(true)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_helper_answer_has_what_the_window_reads() {
        let v = super::helper_json();
        assert!(v["installed"].is_boolean() && v["current"].is_boolean());
        assert!(v["command"].as_str().is_some_and(|c| c.starts_with("sudo ")), "{v}");
    }

    #[test]
    fn a_name_is_hidden_as_a_whole_word() {
        use super::hide_word;
        assert_eq!(hide_word("user anna-lena said, anna-lena: no", "anna-lena", "USER"), "user USER said, USER: no");
        assert_eq!(hide_word("anna_b@host hosanna anna annas", "anna", "USER"), "USER_b@host hosanna USER annas");
        assert_eq!(hide_word("annaanna", "anna", "USER"), "annaanna");
        assert_eq!(hide_word("penjing 0.3", "penjing", "USER"), "penjing 0.3");
    }

    #[test]
    fn report_hides_the_home_folder() {
        let r = super::report();
        let home = std::env::var("HOME").unwrap();
        assert!(!r.contains(&home), "{r}");
        assert!(r.starts_with("penjing "));
    }
}
