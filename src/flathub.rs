//! Apps from Flathub: which Flatpak installation here has it, and installing one.
//! - `offer`: an app there as the user sees it before anything is installed.
//! - `access`: what it may use outside its sandbox, in words.

mod access;
mod offer;

pub(crate) use offer::{Offer, for_github, id_in_link, look};

use crate::plugin;
use serde_json::Value;
use std::process::{Command, Stdio};

const FLATHUB: &str = "https://dl.flathub.org/";

/// Which Flatpak installation has Flathub already: the system's, else the user's (where `restore` adds it if it is
/// missing, with no password). A remote that only calls itself flathub is refused.
fn installation(remotes: impl Fn(&str) -> String) -> Result<&'static str, String> {
    for inst in ["system", "user"] {
        let text = remotes(inst);
        if let Some(url) = text.lines().find_map(|l| l.strip_prefix("flathub\t")) {
            if url.trim().starts_with(FLATHUB) {
                return Ok(inst);
            }
            return Err(format!("the Flatpak source \"flathub\" here leads to {}, not to Flathub", url.trim()));
        }
    }
    Ok("user")
}

fn remotes(inst: &str) -> String {
    Command::new("flatpak")
        .args(["remotes", &format!("--{inst}"), "--columns=name,url"])
        .env("LC_ALL", "C.UTF-8")
        .stderr(Stdio::null())
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}

/// The app is here as a Flatpak, for everyone or for this user, from whatever source.
fn is_installed(app: &str) -> bool {
    Command::new("flatpak")
        .args(["info", app])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

pub(crate) fn has(list: &Value, item: &str) -> bool {
    list.as_array().is_some_and(|a| a.iter().any(|x| x == item))
}

pub(crate) fn install(name: &str, by: &str, app: &str, verified: bool, yes: bool) -> Result<bool, String> {
    let inst = installation(remotes)?;
    let sure = if verified { "where its maker is verified" } else { "which has not checked who publishes it there" };
    eprintln!("{name} by {by}: {app} from Flathub, {sure}.");
    if !yes && !crate::ask::ask(&format!("Install {name}?")) {
        say!("Nothing changed. Run again with -y to install it without asking.");
        return Ok(false);
    }
    let p = plugin::find("flatpak")?;
    p.usable()?;
    let item = format!("{inst}/flathub/{app}");
    let said = p.call("restore", &[&item], true)?;
    if has(&said["have"], &item) {
        say!("{name} is installed already, as a Flatpak.");
        return Ok(true);
    }
    if !has(&said["installed"], &item) {
        let why = said["failed"][0]["error"].as_str().unwrap_or("see the log above");
        eprintln!("{name} was not installed: {why}");
        return Ok(false);
    }
    crate::history::note(format!("installed {app} from Flathub"));
    say!("{name} is installed. It updates with Flatpak apps.");
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_real_flathub_is_used() {
        let with = |system: &'static str, user: &'static str| {
            installation(move |i| if i == "system" { system.into() } else { user.into() })
        };
        let real = "fedora\toci+https://registry.fedoraproject.org\nflathub\thttps://dl.flathub.org/repo/\n";
        assert_eq!(with(real, ""), Ok("system"));
        assert_eq!(with("", real), Ok("user"));
        assert_eq!(with("", ""), Ok("user"), "restore adds it there");
        assert!(with("flathub\thttps://dl.flathub.org.example.com/repo/\n", real).is_err());
        assert!(with("flathub\thttps://example.com/repo/\n", "").unwrap_err().contains("example.com"));
    }
}
