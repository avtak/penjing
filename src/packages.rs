//! `penjing packages`: every package of the system, not only the apps with a launcher; a search in the repositories; and
//! the install of one found there. The lists come from the package manager (plugins/system/packages.py). The install goes
//! through PackageKit as a setup restore does, which refuses a plan that removes something. A package is removed with
//! `penjing uninstall system:NAME`, with the same plan and the same refusals as an app.

use crate::installed::{self, App};
use crate::{plugin, removed, users_own};
use serde_json::Value;

pub fn run(rest: &[String], json: bool, yes: bool) -> Result<bool, String> {
    let words: Vec<&str> = rest.iter().map(String::as_str).collect();
    match words[..] {
        [] => {
            let v = plugin::find("system")?.call("packages", &[], false)?;
            show(&v, json, "packages");
            Ok(true)
        }
        ["search", ref text @ ..] if !text.is_empty() => {
            let v = plugin::find("system")?.call("search", &[&text.join(" ")], false)?;
            show(&v, json, "found");
            Ok(true)
        }
        ["install", name] => {
            users_own("installing a package")?;
            install(name, yes)
        }
        _ => Err("packages [--json] | packages search TEXT [--json] | packages install NAME [-y]".into()),
    }
}

fn show(v: &Value, json: bool, key: &str) {
    if json {
        println!("{v}");
        return;
    }
    let rows = v[key].as_array().map(Vec::as_slice).unwrap_or_default();
    for r in rows {
        let s = |k: &str| r[k].as_str().unwrap_or("");
        let state = match (key, r["have"].is_string(), r["orphan"] == Value::Bool(true)) {
            ("found", true, _) => "installed",
            (_, _, true) => "no source",
            _ => "",
        };
        println!("{:<40} {:<28} {:<10} {}", s("name"), s("version"), state, s("summary"));
    }
    if rows.is_empty() {
        println!("Nothing found.");
    } else if v["more"] == Value::Bool(true) {
        println!("... and more. Add a word to find fewer.");
    }
}

/// A package's name as rpm and dpkg allow it, never an option or a pattern.
fn plain_name(n: &str) -> bool {
    n.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
        && n.chars().all(|c| c.is_ascii_alphanumeric() || "+._-:~".contains(c))
}

fn install(name: &str, yes: bool) -> Result<bool, String> {
    if !plain_name(name) {
        return Err(format!("not a package name: {name:?}"));
    }
    if !yes && !crate::care::confirm(&format!("Install {name} from your system's repositories?"), false, false)? {
        println!("Nothing changed.");
        return Ok(true);
    }
    eprintln!("-> Installing {name}. Your system asks for your password.");
    let v = plugin::find("system")?.call("restore", &[name], true)?;
    let has = |k: &str| v[k].as_array().is_some_and(|a| a.iter().any(|x| x == name));
    if has("have") {
        println!("{name} is installed already.");
        return Ok(true);
    }
    // The system's own records, not what the installer said.
    if installed::manager().is_some_and(|m| removed::package_installed(m, name)) {
        println!("{name} is installed. It updates with System packages.");
        return Ok(true);
    }
    let why = v["failed"][0]["error"].as_str().or_else(|| v["skipped"][0]["reason"].as_str());
    Err(format!("{name} is not installed: {}", why.unwrap_or("see the log above")))
}

/// An installed package without a launcher, by its id `system:NAME`, as an app: for `penjing uninstall`.
pub fn as_app(id: &str) -> Option<App> {
    let name = id.strip_prefix("system:").filter(|n| plain_name(n))?;
    let m = installed::manager()?;
    removed::package_installed(m, name).then(|| App {
        id: id.into(),
        name: name.into(),
        source: "system",
        package: name.into(),
        icon: None,
        bytes: None,
        desktop_ids: vec![],
        launcher_files: vec![],
        installation: None,
        path: None,
        managed: None,
        installed: None,
        used: None,
        usage: None,
        back: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_names_are_plain() {
        assert!(plain_name("gcc-c++") && plain_name("libfoo:i386") && plain_name("7zip") && plain_name("python3.13"));
        for bad in ["-y", "", "a b", "a;b", "*", "a*", "/etc/passwd", "@core", "../x", "a\n"] {
            assert!(!plain_name(bad), "{bad:?}");
        }
        assert!(as_app("flatpak:x").is_none() && as_app("system:-e").is_none());
    }
}
