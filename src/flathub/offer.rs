//! An app on Flathub as the user sees it before anything is installed: from a link to who makes it, whether Flathub
//! verified them, and what the app may use. Two kinds of link lead here: the app's Flathub page, and a GitHub project
//! whose own releases have nothing for this computer and whose README names its app on Flathub (Riff, 28.12.2026).

use super::access;
use crate::suggest::clean;
use crate::{apps, care};
use serde_json::{Value, json};

const API: &str = "https://flathub.org/api/v2";

pub(crate) struct Offer {
    pub id: String,
    name: String,
    about: String,
    by: String,
    /// The web address or account Flathub checked, when it verified who publishes the app there.
    verified: Option<String>,
    open_source: bool,
    license: String,
    version: String,
    size: u64,
    /// What it needs besides itself, downloaded only where it is missing.
    runtime: String,
    access: Vec<String>,
    /// Why Penjing does not install it here.
    blocked: Option<String>,
    installed: bool,
    pub notes: Vec<String>,
    /// The address of its picture.
    picture: Option<String>,
    /// The GitHub projects its Flathub entry names ("owner/name").
    projects: Vec<String>,
}

/// The app ID a link names: its Flathub page (also in another language), its .flatpakref, or its folder at
/// github.com/flathub.
pub(crate) fn id_in_link(link: &str) -> Option<String> {
    let rest = link.trim().strip_prefix("https://").or_else(|| link.trim().strip_prefix("flatpak+https://"))?;
    let (host, path) = rest.split(['?', '#']).next()?.split_once('/')?;
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    let id = match (host, parts.as_slice()) {
        ("flathub.org" | "www.flathub.org", [.., "apps", id] | [.., "apps", "details", id]) => id,
        ("dl.flathub.org", ["repo", "appstream", file]) => file.strip_suffix(".flatpakref")?,
        ("github.com", ["flathub", id, ..]) => id,
        _ => return None,
    };
    is_id(id).then(|| (*id).to_string())
}

/// A Flatpak app ID: at least three parts of letters, digits, _ and -. So it is never an option or a path.
fn is_id(id: &str) -> bool {
    let part = |p: &str| {
        p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            && p.bytes().next().is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
    };
    id.len() <= 255 && id.split('.').count() >= 3 && id.split('.').all(part)
}

/// Flathub's answer about one app. Ok(None): it does not know the app.
fn ask(what: &str, id: &str) -> Result<Option<Value>, String> {
    let url = format!("{API}/{what}/{id}");
    let o = apps::cmd("curl")
        .args(["-sSL", "-m", "30", "-w", "\n%{http_code}", "--", &url])
        .output()
        .map_err(|e| format!("curl: {e}"))?;
    let text = String::from_utf8_lossy(&o.stdout).into_owned();
    let (body, code) = text.trim_end().rsplit_once('\n').unwrap_or(("", ""));
    match code {
        "200" if o.status.success() => {
            serde_json::from_str(body).map(Some).map_err(|e| format!("Flathub's answer cannot be read: {e}"))
        }
        "404" => Ok(None),
        _ => Err("Flathub gave no answer. Try again later.".into()),
    }
}

/// Everything the user should see about an app, from Flathub and from this computer.
pub(crate) fn look(id: &str) -> Result<Offer, String> {
    let not_there = || format!("Flathub has no app with the ID {id}.");
    let app = ask("appstream", id)?.ok_or_else(not_there)?;
    let summary = ask("summary", id)?.ok_or_else(not_there)?;
    let check = ask("verification", &format!("{id}/status"))?.unwrap_or_default();
    let mut o = read(id, &app, &summary, &check)?;
    o.installed = super::is_installed(id);
    if !crate::plugin::on_path("flatpak") {
        o.blocked = Some("It comes as a Flatpak, and Flatpak is not set up (Preferences, Sources).".into());
    }
    Ok(o)
}

fn read(id: &str, app: &Value, summary: &Value, check: &Value) -> Result<Offer, String> {
    let t = |v: &Value, max: usize| clean(v.as_str().unwrap_or(""), max);
    let name = t(&app["name"], 80);
    let kind = app["type"].as_str().unwrap_or("");
    if name.is_empty() || !matches!(kind, "desktop-application" | "desktop" | "console-application") {
        return Err(format!("{id} on Flathub is not an app by itself (\"{}\").", clean(kind, 40)));
    }
    let arch = std::env::consts::ARCH;
    let blocked = if app["is_eol"] == json!(true) {
        Some("Flathub marks it as ended: it gets no more updates, so Penjing does not install it.".to_string())
    } else if !super::has(&summary["arches"], arch) {
        Some(format!("Its maker does not publish it for this computer ({arch})."))
    } else {
        None
    };
    let meta = &summary["metadata"];
    let runtime = t(&meta["runtimeName"], 80);
    let mut notes = vec![];
    if meta["runtimeIsEol"] == json!(true) {
        notes.push(format!("It is built on {runtime}, which gets no more security updates."));
    }
    let verified = (check["verified"] == json!(true)).then(|| match check["method"].as_str() {
        Some("website") => t(&check["website"], 100),
        Some("login_provider") => {
            format!("{} on {}", t(&check["login_name"], 60), t(&check["login_provider"], 30))
        }
        _ => "Flathub".into(),
    });
    let mut projects: Vec<String> = app["urls"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(_, u)| apps::github_repo(u.as_str()?))
        .filter(|r| !r.to_ascii_lowercase().starts_with("flathub/"))
        .collect();
    projects.sort();
    projects.dedup();
    Ok(Offer {
        id: id.to_string(),
        name,
        about: t(&app["summary"], 200),
        by: t(&app["developer_name"], 100),
        verified,
        open_source: app["is_free_license"] == json!(true),
        // A closed app's licence is a web address, which says nothing here.
        license: t(&app["project_license"], 60).split('=').next().unwrap_or("").to_string(),
        version: t(&app["releases"][0]["version"], 40),
        size: summary["download_size"].as_u64().unwrap_or(0),
        runtime,
        access: access::words(&meta["permissions"]).iter().map(|w| clean(w, 300)).collect(),
        blocked,
        installed: false,
        picture: app["icon"].as_str().map(String::from),
        notes,
        projects,
    })
}

/// The Flathub app of a GitHub project: the one its README links to. The Flathub entry should name the project too;
/// where it does not, the user is told, because anyone can write any link into a README.
pub(crate) fn for_github(link: &str) -> Option<Offer> {
    let repo = apps::github_repo(link)?;
    let ids = ids_in_text(&apps::readme(&repo)?);
    // A README that names many apps is a list of apps, not one app's page.
    if ids.is_empty() || ids.len() > 4 {
        return None;
    }
    let only = ids.len() == 1;
    for id in &ids {
        let Ok(mut o) = look(id) else { continue };
        let same = names(&o.projects, &repo, apps::renamed_to);
        if !same && !only {
            continue;
        }
        o.notes.insert(0, format!("{repo} publishes nothing on GitHub that Penjing can install here. Its README names this app on Flathub."));
        if !same {
            o.notes.insert(
                1,
                format!("The app's entry on Flathub does not name {repo}. Look at its page before you install it."),
            );
        }
        return Some(o);
    }
    None
}

/// `repo` is one of `projects`, or one of them is its older name (GitHub leads an old name to the new one).
fn names(projects: &[String], repo: &str, renamed_to: impl Fn(&str) -> Option<String>) -> bool {
    projects.iter().any(|p| p.eq_ignore_ascii_case(repo))
        || projects.iter().take(3).any(|p| renamed_to(p).is_some_and(|n| n.eq_ignore_ascii_case(repo)))
}

/// The Flathub apps a text links to, each once, in its order.
fn ids_in_text(text: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for (at, _) in text.match_indices("https://") {
        let link = text[at..].split(|c: char| c.is_whitespace() || "\"'<>()[]`|,".contains(c)).next().unwrap_or("");
        if link.contains("/flathub/") && link.contains("github.com") {
            continue; // the packaging's own project, often named beside the app of something else
        }
        if let Some(id) = id_in_link(link.trim_end_matches(['.', ';', ':']))
            && !out.contains(&id)
        {
            out.push(id);
        }
    }
    out
}

impl Offer {
    pub(crate) fn page(&self) -> String {
        format!("https://flathub.org/apps/{}", self.id)
    }

    pub(crate) fn json(&self) -> Value {
        json!({"id": self.id, "installed": self.installed, "notes": self.notes, "icon": crate::logos::of_flathub(&self.id, self.picture.as_deref()),
               "flathub": {"id": self.id, "name": self.name, "about": self.about, "by": self.by, "verified": self.verified,
                           "open_source": self.open_source, "license": self.license, "version": self.version,
                           "size": self.size, "runtime": self.runtime, "access": self.access, "page": self.page(),
                           "installed": self.installed, "blocked": self.blocked}})
    }

    pub(crate) fn print(&self) {
        for n in &self.notes {
            eprintln!("-> {n}");
        }
        say!("App:       {} {} ({})", self.name, self.version, self.id);
        say!("What:      {}", self.about);
        say!("By:        {}", self.by);
        say!(
            "Verified:  {}",
            match &self.verified {
                Some(who) => format!("yes, Flathub checked {who}"),
                None => "no: Flathub has not checked who publishes it".into(),
            }
        );
        say!("License:   {}{}", self.license, if self.open_source { " (open source)" } else { "" });
        say!("Download:  {}, and {} if it is not here yet", care::human(self.size), self.runtime);
        say!("It can use:");
        for a in &self.access {
            say!("  - {a}");
        }
        if self.access.is_empty() {
            say!("  - nothing outside its sandbox");
        }
        say!("Page:      {}", self.page());
    }

    /// What to do after looking at it.
    pub(crate) fn next_step(&self) -> String {
        match &self.blocked {
            _ if self.installed => "It is installed already, as a Flatpak. It updates with Flatpak apps.".into(),
            Some(why) => format!("Not installed. {why}"),
            None => format!("Not installed. To install it: penjing add {} --write", self.page()),
        }
    }

    /// Installs what was shown: Ok(false) when the user said no or it did not arrive.
    pub(crate) fn install(&self, yes: bool) -> Result<bool, String> {
        if self.installed {
            say!("{}", self.next_step());
            return Ok(true);
        }
        if let Some(why) = &self.blocked {
            return Err(format!("{}: {why}", self.name));
        }
        super::install(&self.name, &self.by, &self.id, self.verified.is_some(), yes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_names_its_app() {
        for l in [
            "https://flathub.org/apps/dev.diegovsky.Riff",
            "https://flathub.org/apps/details/dev.diegovsky.Riff",
            "https://flathub.org/en/apps/dev.diegovsky.Riff?x=1#top",
            " https://flathub.org/pt-BR/apps/dev.diegovsky.Riff/ ",
            "https://dl.flathub.org/repo/appstream/dev.diegovsky.Riff.flatpakref",
            "flatpak+https://dl.flathub.org/repo/appstream/dev.diegovsky.Riff.flatpakref",
            "https://github.com/flathub/dev.diegovsky.Riff",
        ] {
            assert_eq!(id_in_link(l).as_deref(), Some("dev.diegovsky.Riff"), "{l}");
        }
        for l in [
            "https://flathub.org/apps/search/x",
            "https://flathub.org/apps/collection/popular",
            "https://flathub.org/apps/--user.a.b",
            "https://flathub.org/apps/a.b.c;rm",
            "https://flathub.org.example.com/apps/dev.diegovsky.Riff",
            "https://example.com/flathub.org/apps/dev.diegovsky.Riff",
            "http://flathub.org/apps/dev.diegovsky.Riff",
            "https://github.com/Riff-Developers/riff",
            "/home/u/flathub.org/apps/a.b.c",
        ] {
            assert_eq!(id_in_link(l), None, "{l}");
        }
    }

    #[test]
    fn a_readme_names_its_app_once() {
        let t = r#"<a href="https://flathub.org/apps/details/dev.diegovsky.Riff"><img src="https://flathub.org/api/badge?svg"/></a>
            [Flathub](https://flathub.org/apps/dev.diegovsky.Riff). See https://docs.flathub.org/docs/for-app-authors/requirements
            and https://github.com/flathub/org.other.App"#;
        assert_eq!(ids_in_text(t), ["dev.diegovsky.Riff"]);
        assert!(ids_in_text("nothing here").is_empty());
    }

    #[test]
    fn a_renamed_project_is_the_same_one() {
        let p = ["Diegovsky/riff".to_string()];
        let to = |r: &str| (r == "Diegovsky/riff").then(|| "Riff-Developers/riff".to_string());
        assert!(names(&p, "riff-developers/Riff", to) && names(&p, "diegovsky/riff", |_| None));
        assert!(!names(&p, "someone/else", to) && !names(&[], "a/b", to));
    }

    fn app() -> Value {
        json!({"type": "desktop-application", "name": "Riff\n", "summary": "Stream Spotify", "developer_name": "Diego Augusto",
               "is_free_license": true, "project_license": "MIT", "is_eol": false, "releases": [{"version": "26.12"}],
               "urls": {"homepage": "https://github.com/Diegovsky/riff", "bugtracker": "https://github.com/Diegovsky/riff/issues",
                        "help": "https://github.com/flathub/x.y.Z/issues"}})
    }

    fn summary() -> Value {
        json!({"arches": ["x86_64", "aarch64"], "download_size": 29_710_333,
               "metadata": {"runtimeName": "GNOME 51", "runtimeIsEol": false, "permissions": {"shared": ["network"]}}})
    }

    #[test]
    fn the_card_says_who_and_whether_flathub_checked_them() {
        let site = json!({"verified": true, "method": "website", "website": "diegovsky.dev"});
        let o = read("dev.diegovsky.Riff", &app(), &summary(), &site).unwrap();
        assert_eq!((o.name.as_str(), o.verified.as_deref()), ("Riff", Some("diegovsky.dev")));
        assert_eq!(o.projects, ["Diegovsky/riff"]);
        assert!(o.blocked.is_none() && o.notes.is_empty() && o.access.len() == 1);
        let login =
            json!({"verified": true, "method": "login_provider", "login_provider": "github", "login_name": "someone"});
        let o = read("a.b.C", &app(), &summary(), &login).unwrap();
        assert_eq!(o.verified.as_deref(), Some("someone on github"));
        let o = read("a.b.C", &app(), &summary(), &json!({"verified": false, "website": "spotify.com"})).unwrap();
        assert!(o.verified.is_none(), "a name alone is no proof");
    }

    #[test]
    fn what_is_no_app_or_ended_or_for_another_computer_is_not_installed() {
        let mut a = app();
        a["type"] = json!("addon");
        assert!(read("a.b.C", &a, &summary(), &Value::Null).is_err());
        let mut a = app();
        a["is_eol"] = json!(true);
        assert!(read("a.b.C", &a, &summary(), &Value::Null).unwrap().blocked.unwrap().contains("ended"));
        let mut s = summary();
        s["arches"] = json!(["riscv64"]);
        s["metadata"]["runtimeIsEol"] = json!(true);
        let o = read("a.b.C", &app(), &s, &Value::Null).unwrap();
        assert!(o.blocked.unwrap().contains("this computer") && o.notes[0].contains("no more security updates"));
    }
}
