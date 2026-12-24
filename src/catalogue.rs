//! `penjing get`: apps the user can pick (repos/catalogue.toml), each from its own maker: the maker's signed repository
//! (repos.rs adds it), the maker's releases that Penjing already knows (apps/), the maker's own package on npm, or
//! Flathub where it has the "verified" mark. A tool its maker installs only with a script of its own gets its page: Penjing
//! runs no script from the internet. The list is inside penjing, so what an app's source is cannot change without a new
//! version. Installing goes the ways that were there already (`repo add`, the plugins' `restore`, the first install of a
//! known app), and each looks afterwards whether the app arrived.

use crate::installed::App;
use crate::{plugin, repos};
use serde::Deserialize;
use serde_json::{Value, json};
use std::process::{Command, Stdio};

const CATALOGUE: &str = include_str!("../repos/catalogue.toml");
const FLATHUB: &str = "https://dl.flathub.org/";

#[derive(Deserialize)]
struct Catalogue {
    app: Vec<Entry>,
}

#[derive(Deserialize, Clone, Default)]
#[serde(deny_unknown_fields)]
struct Entry {
    id: String,
    name: String,
    category: String,
    about: String,
    /// Who makes and publishes it.
    by: String,
    page: String,
    #[serde(default)]
    open_source: bool,
    /// An id of vendors.toml.
    vendor: Option<String>,
    /// A Flathub app ID with the "verified" mark.
    flatpak: Option<String>,
    /// An app of Penjing's own list (apps/), from its maker's releases or feed.
    known: Option<String>,
    /// The maker's own package on npm, for its command-line tool.
    npm: Option<String>,
    /// Its maker installs it only with a script of its own: the user is sent to its page.
    #[serde(default)]
    script: bool,
    /// Commands it puts on PATH: one of them there means it is installed (a tool has no launcher).
    #[serde(default)]
    commands: Vec<String>,
    /// Flathub has it for x86_64 only.
    #[serde(default)]
    pc_only: bool,
    /// The same app as a system package, under any name.
    #[serde(default)]
    packages: Vec<String>,
}

/// Where an app would come from on this computer.
#[derive(Debug, PartialEq, Clone)]
enum Way {
    Repository {
        vendor: String,
    },
    Known {
        id: String,
    },
    Npm {
        package: String,
    },
    Flathub {
        app: String,
    },
    /// Only its page: the maker's own installer.
    Page,
}

impl Way {
    fn word(&self) -> &'static str {
        match self {
            Way::Repository { .. } => "repository",
            Way::Known { .. } => "releases",
            Way::Npm { .. } => "npm",
            Way::Flathub { .. } => "flathub",
            Way::Page => "page",
        }
    }
}

/// What this computer can install from.
struct Here {
    system: Option<repos::System>,
    /// The root helper, which adds repositories, and whether its own list of vendors is this penjing's.
    helper: bool,
    helper_current: bool,
    flatpak: bool,
    npm: bool,
    /// The apps of apps/ that cannot be installed on this system, with why (an .rpm on Ubuntu).
    known_not_here: Vec<(String, String)>,
    arch: &'static str,
}

impl Here {
    fn look() -> Here {
        Here {
            system: repos::system(),
            helper: repos::helper_here(),
            helper_current: repos::helper_current(),
            flatpak: plugin::on_path("flatpak"),
            npm: plugin::on_path("npm"),
            known_not_here: crate::apps::catalogue()
                .into_iter()
                .filter_map(|(id, text)| Some((id, crate::apps::recorded(&text).ok()?.wrong_system?)))
                .collect(),
            arch: std::env::consts::ARCH,
        }
    }
}

fn entries() -> Result<Vec<Entry>, String> {
    toml::from_str::<Catalogue>(CATALOGUE).map(|c| c.app).map_err(|e| e.to_string())
}

/// The maker's own repository first: the app then updates with the system, outside a sandbox that may limit it. Then
/// its releases, its npm package, and Flathub. Err: why it cannot be installed here (the first way's reason).
fn way(e: &Entry, here: &Here) -> Result<Way, String> {
    let vendor = e.vendor.as_ref().map(|id| {
        let v = repos::vendors().into_iter().find(|v| v.id == *id).ok_or("its repository is not known")?;
        let s = here.system.as_ref().ok_or("its maker has a repository for dnf, apt and zypper only")?;
        repos::resolve(&v, s)?;
        if !here.helper {
            return Err(
                "Penjing's root helper adds its repository, and it is not installed (Preferences, Security)".into()
            );
        }
        if !here.helper_current {
            return Err(
                "its repository is new: install Penjing's root helper again first (Preferences, Security)".into()
            );
        }
        Ok::<Way, String>(Way::Repository { vendor: id.clone() })
    });
    let known = e.known.as_ref().map(|id| match here.known_not_here.iter().find(|(k, _)| k == id) {
        Some((_, why)) => Err(why.clone()),
        None => Ok(Way::Known { id: id.clone() }),
    });
    let npm = e.npm.as_ref().map(|p| {
        if here.npm {
            Ok(Way::Npm { package: p.clone() })
        } else {
            Err("it comes from npm, and npm is not installed (Preferences, Sources)".into())
        }
    });
    let flathub = e.flatpak.as_ref().map(|app| {
        if e.pc_only && here.arch != "x86_64" {
            return Err("its maker publishes it for PCs (x86_64) only".into());
        }
        if !here.flatpak {
            return Err("it comes as a Flatpak, and Flatpak is not set up (Preferences, Sources)".into());
        }
        Ok::<Way, String>(Way::Flathub { app: app.clone() })
    });
    let page = e.script.then_some(Ok(Way::Page));
    let tries: Vec<Result<Way, String>> = [vendor, known, npm, flathub, page].into_iter().flatten().collect();
    let first_err = tries.iter().find_map(|t| t.as_ref().err().cloned());
    tries.into_iter().find_map(Result::ok).ok_or_else(|| first_err.unwrap_or_else(|| "it has no source".into()))
}

/// The installed app this entry is, whatever it was installed from: its Flatpak ID, a package name, its name, or (a tool
/// with no launcher) one of its commands.
fn installed_as(e: &Entry, apps: &[App], here: &Here) -> Option<&'static str> {
    if let Some(a) = have(e, apps) {
        return Some(source_words(a));
    }
    // A tool with no launcher (Docker, Tailscale) is in no list of apps: ask for its package.
    let pm = here.system.as_ref().map(|s| s.pm.as_str());
    if pm.is_some_and(|pm| e.packages.iter().any(|p| repos::installed_version(pm, p).is_some())) {
        return Some("as a system package");
    }
    e.commands.iter().any(|c| plugin::on_path(c)).then_some("as a command")
}

/// The installed app with a launcher this entry is: its Flatpak ID, a package name, or its name.
fn have<'a>(e: &Entry, apps: &'a [App]) -> Option<&'a App> {
    apps.iter().find(|a| {
        (a.source == "flatpak" && e.flatpak.as_deref() == Some(a.package.as_str()))
            || (a.source == "system" && e.packages.contains(&a.package))
            || (a.source == "penjing" && e.known.as_deref() == Some(a.package.as_str()))
            || a.name.eq_ignore_ascii_case(&e.name)
    })
}

fn source_words(a: &App) -> &'static str {
    match a.source {
        "flatpak" => "as a Flatpak",
        "snap" => "as a Snap",
        "system" => "as a system package",
        _ => "in your home folder",
    }
}

fn row(e: &Entry, here: &Here, apps: &[App], icon: impl Fn(&str) -> Option<std::path::PathBuf>) -> Value {
    let there = have(e, apps);
    let installed = installed_as(e, apps, here);
    let mut v = json!({"id": e.id, "name": e.name, "category": e.category, "about": e.about, "by": e.by, "page": e.page,
                       "open_source": e.open_source, "installed": installed,
                       "icon": there.and_then(|a| a.icon.clone()).or_else(|| e.flatpak.as_deref().and_then(&icon))});
    match way(e, here) {
        Ok(w) => {
            v["way"] = json!(w.word());
            v["available"] = json!(true);
        }
        Err(why) => {
            v["available"] = json!(false);
            v["why"] = json!(why);
        }
    }
    v
}

/// `penjing get [--json]`
pub fn list(as_json: bool) -> Result<bool, String> {
    let (here, apps) = (Here::look(), crate::installed::all());
    let roots = crate::icons::Roots::system();
    let icon = |id: &str| crate::icons::resolve(&roots, id, None);
    let mut rows: Vec<Value> = entries()?.iter().map(|e| row(e, &here, &apps, icon)).collect();
    if crate::history::agent() {
        // Where the pictures lie is for the window; to an agent it is only length.
        for r in rows.iter_mut().filter_map(Value::as_object_mut) {
            r.remove("icon");
        }
    }
    if as_json {
        say!("{}", json!({ "apps": rows }));
        return Ok(true);
    }
    let mut category = "";
    for r in &rows {
        let t = |k: &str| r[k].as_str().unwrap_or("");
        if t("category") != category {
            category = t("category");
            say!("\n{category}");
        }
        let state = match (r["installed"].is_string(), r["available"] == json!(true)) {
            (true, _) => "installed".to_string(),
            (_, true) => t("about").to_string(),
            _ => format!("not here: {}", t("why")),
        };
        say!("  {:<20} {:<24} {state}", t("id"), t("name"));
    }
    say!("\nInstall one: penjing get ID");
    Ok(true)
}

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

/// `penjing get ID [-y]`: Ok(false) when the user said no or it did not arrive.
pub fn install(id: &str, yes: bool) -> Result<bool, String> {
    let e = entries()?.into_iter().find(|e| e.id == id).ok_or_else(|| format!("no app \"{id}\" (see: penjing get)"))?;
    let here = Here::look();
    if let Some(how) = installed_as(&e, &crate::installed::all(), &here) {
        say!("{} is installed already, {how}.", e.name);
        return Ok(true);
    }
    match way(&e, &here).map_err(|why| format!("{} cannot be installed here: {why}", e.name))? {
        Way::Repository { vendor } => repos::add(&vendor, yes),
        Way::Flathub { app } => from_flathub(&e, &app, yes),
        Way::Known { id } => by_plugin(&e, "github-release", "update", &id, "its maker's releases", yes),
        Way::Npm { package } => by_plugin(&e, "npm", "restore", &package, "its maker's package on npm", yes),
        Way::Page => Err(format!(
            "{}'s maker installs it only with a script of its own, and Penjing runs none from the internet. It is on {}. Once it is there, Penjing keeps it up to date.",
            e.name, e.page
        )),
    }
}

/// The first install through a plugin that was there already: the known app's own update (github-release), or npm's
/// restore. Each looks afterwards whether it arrived.
fn by_plugin(e: &Entry, plugin_id: &str, sub: &str, item: &str, from: &str, yes: bool) -> Result<bool, String> {
    eprintln!("{} by {}: from {from}.", e.name, e.by);
    if !yes && !crate::ask::ask(&format!("Install {}?", e.name)) {
        say!("Nothing changed. Run again with -y to install it without asking.");
        return Ok(false);
    }
    let p = plugin::find(plugin_id)?;
    p.usable()?;
    let said = p.call(sub, &[item], true)?;
    // There already, but where no list of apps shows it: npm's folder is not on PATH yet, say (review 24.12.2026).
    if has(&said["have"], item) {
        say!("{} is installed already, {from}.", e.name);
        return Ok(true);
    }
    if !has(&said[if sub == "update" { "updated" } else { "installed" }], item) {
        let why = said["failed"][0]["error"].as_str().unwrap_or("see the log above");
        eprintln!("{} was not installed: {why}", e.name);
        return Ok(false);
    }
    say!("{} is installed. Penjing keeps it up to date.", e.name);
    Ok(true)
}

fn has(list: &Value, item: &str) -> bool {
    list.as_array().is_some_and(|a| a.iter().any(|x| x == item))
}

fn from_flathub(e: &Entry, app: &str, yes: bool) -> Result<bool, String> {
    let inst = installation(remotes)?;
    eprintln!("{} by {}: {app} from Flathub, where its maker is verified.", e.name, e.by);
    if !yes && !crate::ask::ask(&format!("Install {}?", e.name)) {
        say!("Nothing changed. Run again with -y to install it without asking.");
        return Ok(false);
    }
    let p = plugin::find("flatpak")?;
    p.usable()?;
    let item = format!("{inst}/flathub/{app}");
    let said = p.call("restore", &[&item], true)?;
    if has(&said["have"], &item) {
        say!("{} is installed already, as a Flatpak.", e.name);
        return Ok(true);
    }
    if !has(&said["installed"], &item) {
        let why = said["failed"][0]["error"].as_str().unwrap_or("see the log above");
        eprintln!("{} was not installed: {why}", e.name);
        return Ok(false);
    }
    crate::history::note(format!("installed {app} from Flathub"));
    say!("{} is installed. It updates with Flatpak apps.", e.name);
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn here(pm: &str, helper: bool, flatpak: bool, arch: &'static str) -> Here {
        let machine = if pm == "apt" { "amd64" } else { "x86_64" }.to_string();
        let (os, codename) = if pm == "apt" { ("ubuntu", "noble") } else { ("fedora", "") };
        let system = (!pm.is_empty()).then(|| repos::System {
            pm: pm.into(),
            os: vec![os.into()],
            codename: codename.into(),
            machine,
            releasever: "45".into(),
        });
        Here { system, helper, helper_current: true, flatpak, npm: true, known_not_here: vec![], arch }
    }

    fn entry(id: &str) -> Entry {
        entries().unwrap().into_iter().find(|e| e.id == id).unwrap()
    }

    #[test]
    fn the_list_is_sound() {
        let all = entries().unwrap();
        let vendors = repos::vendors();
        let id_ok =
            |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        for (k, e) in all.iter().enumerate() {
            assert!(id_ok(&e.id) && !e.id.starts_with('-'), "{}", e.id);
            assert!(!all[..k].iter().any(|o| o.id == e.id || o.name == e.name), "{} is there twice", e.id);
            assert!(e.page.starts_with("https://"), "{}", e.page);
            assert!(!e.by.is_empty() && (5..=90).contains(&e.about.len()) && !e.about.ends_with('.'), "{}", e.id);
            let ways = [e.vendor.is_some(), e.known.is_some(), e.npm.is_some(), e.flatpak.is_some(), e.script];
            assert!(ways.contains(&true), "{} has no source", e.id);
            if let Some(k) = &e.known {
                assert!(crate::apps::catalogue().iter().any(|(id, _)| id == k), "{k} is not in apps/");
            }
            if let Some(p) = &e.npm {
                // The maker's own scope, and a command to see that it is there.
                assert!(p.starts_with('@') && p.contains('/') && !e.commands.is_empty(), "{}", e.id);
            }
            if e.script {
                assert!(!e.commands.is_empty(), "{}: once it is there, it must be seen", e.id);
            }
            if let Some(v) = &e.vendor {
                let v = vendors.iter().find(|x| x.id == *v).unwrap_or_else(|| panic!("{v} is not in vendors.toml"));
                assert!(e.packages.contains(&v.package), "{}: an installed {} must be seen", e.id, v.package);
            }
            if let Some(f) = &e.flatpak {
                let ok =
                    f.split('.').count() >= 3 && f.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
                assert!(ok && !f.starts_with('-'), "{f}");
            }
        }
        // One category is one block of the list.
        let mut seen: Vec<&str> = vec![];
        for e in &all {
            if seen.last() != Some(&e.category.as_str()) {
                assert!(!seen.contains(&e.category.as_str()), "{} is in two places", e.category);
                seen.push(&e.category);
            }
        }
        // Every vendor penjing knows can be picked here.
        for v in &vendors {
            assert!(all.iter().any(|e| e.vendor.as_deref() == Some(&v.id)), "{} is not in the list", v.id);
        }
    }

    #[test]
    fn an_app_comes_from_its_maker_by_the_best_way_here() {
        let repo = |v: &str| Ok(Way::Repository { vendor: v.into() });
        let hub = |a: &str| Ok(Way::Flathub { app: a.into() });
        let brave = entry("brave");
        assert_eq!(way(&brave, &here("dnf", true, true, "x86_64")), repo("brave"));
        assert_eq!(way(&brave, &here("dnf", false, true, "x86_64")), hub("com.brave.Browser"), "no helper: Flathub");
        assert_eq!(way(&brave, &here("", true, true, "x86_64")), hub("com.brave.Browser"), "Arch: Flathub");
        assert!(
            way(&brave, &here("dnf", false, false, "x86_64")).unwrap_err().contains("root helper"),
            "the first way's reason"
        );
        // Signal's own repository is for apt only, and the Flathub one is not by its maker.
        assert_eq!(way(&entry("signal"), &here("apt", true, true, "x86_64")), repo("signal"));
        assert!(way(&entry("signal"), &here("dnf", true, true, "x86_64")).unwrap_err().contains("apt only"));
        assert!(way(&entry("obs-studio"), &here("dnf", true, true, "aarch64")).unwrap_err().contains("PCs"));
        assert!(way(&entry("google-chrome"), &here("dnf", false, true, "x86_64")).unwrap_err().contains("root helper"));
        // A helper from an older version does not know the newer repositories yet.
        let old = Here { helper_current: false, ..here("dnf", true, true, "x86_64") };
        assert!(way(&entry("claude-code"), &old).unwrap_err().contains("again"));
        assert_eq!(way(&entry("brave"), &old), hub("com.brave.Browser"));
        // The maker's releases that Penjing knows, its npm package, or only its page.
        assert_eq!(way(&entry("t3code"), &here("apt", false, false, "x86_64")), Ok(Way::Known { id: "t3code".into() }));
        let rpm_only =
            Here { known_not_here: vec![("opencode".into(), "an .rpm".into())], ..here("apt", true, true, "x86_64") };
        assert_eq!(way(&entry("opencode"), &rpm_only), Err("an .rpm".into()));
        assert_eq!(
            way(&entry("codex"), &here("dnf", true, true, "x86_64")),
            Ok(Way::Npm { package: "@openai/codex".into() })
        );
        let no_npm = Here { npm: false, ..here("dnf", true, true, "x86_64") };
        assert!(way(&entry("codex"), &no_npm).unwrap_err().contains("npm"));
        assert_eq!(way(&entry("hermes"), &here("dnf", true, true, "x86_64")), Ok(Way::Page));
    }

    #[test]
    fn an_app_that_is_there_already_is_seen() {
        let app = |name: &str, source: &'static str, package: &str| App {
            name: name.into(),
            source,
            package: package.into(),
            ..App::default()
        };
        let gimp = entry("gimp");
        assert!(have(&gimp, &[app("GNU Image Manipulation Program", "system", "gimp")]).is_some());
        assert!(have(&gimp, &[app("x", "flatpak", "org.gimp.GIMP")]).is_some());
        assert!(have(&gimp, &[app("Gimp", "appimage", "Gimp.AppImage")]).is_some());
        assert!(have(&gimp, &[app("gimp help", "system", "gimp-help"), app("x", "snap", "gimp")]).is_none());
        let r = row(&gimp, &here("dnf", true, true, "x86_64"), &[app("GIMP", "snap", "gimp")], |_| None);
        assert_eq!(r["installed"], json!("as a Snap"));
        assert_eq!((&r["available"], &r["way"]), (&json!(true), &json!("flathub")));
    }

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
