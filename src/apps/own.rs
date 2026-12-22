//! What other parts of penjing ask about its apps: what it installed, where an app comes from, what a snapshot holds.

use super::back::{kept, old_file};
use super::exec::{apt_system, home, state_dir};
use super::manifest::{Install, Manifest, expand, manifest_path, manifests, names_ok, plain};
use super::presence::on_disk;
use super::swap::backup_stamp;
use std::path::{Path, PathBuf};

/// The page to read about an app penjing installs: its manifest's homepage, else its GitHub repository.
pub fn homepage(id: &str) -> Option<String> {
    let m = manifests().into_iter().find(|m| m.id == id)?;
    let page = m.homepage.clone().or_else(|| m.source.github.as_ref().map(|g| format!("https://github.com/{g}")))?;
    (page.starts_with("https://") && !page.chars().any(|c| c.is_whitespace() || c.is_control())).then_some(page)
}

/// What penjing installed (or keeps updated) for one manifest, for the Apps section and for uninstalling it.
pub struct Own {
    pub id: String,
    pub name: String,
    /// appimage, tar, deb-unpack, binary, updater, rpm, deb, flatpak-bundle
    pub kind: String,
    /// The install (a file or a folder), for the kinds that put one in the home folder.
    pub path: Option<PathBuf>,
    /// `~/.local/bin/<link>`.
    pub link: Option<PathBuf>,
    pub version_file: Option<PathBuf>,
    /// The package (rpm, deb) or Flatpak ID the manifest keeps updated.
    pub package: Option<String>,
    /// The user's manifest file; None for one that ships with penjing.
    pub manifest: Option<PathBuf>,
    /// Old installs and leftovers of an update beside the install: `.bak-VERSION-TIME` folders, `.old`, `.part`.
    pub backups: Vec<PathBuf>,
    /// The version `penjing go-back` would put back, when an update kept one.
    pub back: Option<String>,
}

/// Every app penjing has a manifest for on this machine (the user's, and built-in ones whose app is here).
pub fn own() -> Vec<Own> {
    manifests()
        .into_iter()
        .map(|m| {
            let path = m.install.path.as_deref().map(expand);
            let backups = path
                .as_deref()
                .and_then(|p| Some((p.parent()?, p.file_name()?.to_str()?)))
                .map(|(dir, base)| {
                    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
                        .map(|rd| {
                            rd.flatten()
                                .filter_map(|e| e.file_name().into_string().ok())
                                .filter(|n| {
                                    backup_stamp(n, base).is_some()
                                        || *n == format!("{base}.old")
                                        || *n == format!("{base}.part")
                                })
                                .map(|n| dir.join(n))
                                .collect()
                        })
                        .unwrap_or_default();
                    v.sort();
                    v
                })
                .unwrap_or_default();
            // A plain program's older copy is in the state folder: it goes with the app too.
            let mut backups = backups;
            backups.extend(old_file(&m, &state_dir()).filter(|f| m.install.kind == "binary" && f.is_file()));
            let user_file = manifest_path(&m.id);
            Own {
                back: kept(&m, &state_dir()).map(|k| k.version),
                package: m.install.rpm.clone().or(m.install.deb.clone()).or(m.install.flatpak.clone()),
                link: m.install.link.as_ref().map(|l| home().join(".local/bin").join(l)),
                version_file: m.install.version_file.as_deref().map(expand),
                manifest: (!m.builtin && user_file.is_file()).then_some(user_file),
                kind: m.install.kind.clone(),
                id: m.id,
                name: m.name,
                path,
                backups,
            }
        })
        .collect()
}

/// What a drafted manifest says about where an app comes from, for a suggestion the user judges (suggest.rs).
pub struct Origin {
    pub name: String,
    /// "GitHub releases of owner/app", "the download page on example.com".
    pub source: String,
    /// Who publishes it, as the source itself names them: a GitHub account or a web address. Never what the app
    /// calls itself.
    pub owner: String,
    pub owner_link: String,
    /// install.kind: appimage, tar, rpm, deb ...
    pub kind: String,
    /// The command it would get in ~/.local/bin: its link, or, for a plain program, the file itself.
    pub link: Option<String>,
}

/// The name a manifest's app takes in ~/.local/bin. A plain program (kind "binary") has no `link` line: its file is
/// the command.
fn command_name(i: &Install) -> Option<String> {
    if i.kind == "binary" {
        return Path::new(i.path.as_deref()?).file_name().map(|f| f.to_string_lossy().into_owned());
    }
    i.link.clone()
}

/// Where the manifest's updates come from. None for a manifest with no source to check (`manual`, `updater`).
pub fn origin(toml: &str) -> Option<Origin> {
    let m = Manifest::read(toml).ok()?;
    let s = &m.source;
    let link = command_name(&m.install);
    if let Some(g) = &s.github {
        let owner = g.split('/').next().filter(|o| !o.is_empty())?.to_string();
        return Some(Origin {
            name: m.name,
            source: format!("GitHub releases of {g}"),
            owner_link: format!("https://github.com/{owner}"),
            owner: format!("{owner} on GitHub"),
            kind: m.install.kind,
            link,
        });
    }
    let host = crate::netguard::https_host(s.feed.as_deref()?).ok()?;
    let what = match s.format.as_deref() {
        Some("electron") => "the update feed on",
        Some("redirect") => "a \"latest\" download link on",
        Some("page") => "the download page on",
        Some("apt") => "an apt repository on",
        Some("json") => "the version list on",
        _ => return None,
    };
    Some(Origin {
        name: m.name,
        source: format!("{what} {host}"),
        owner_link: format!("https://{host}"),
        owner: host,
        kind: m.install.kind,
        link,
    })
}

/// What `penjing setup restore` needs to know about a recorded manifest.
pub struct Recorded {
    pub id: String,
    pub name: String,
    /// Why this system cannot install it (a .rpm app on Ubuntu), if so.
    pub wrong_system: Option<String>,
    /// Where new versions come from, in a few words; an updater command is always named.
    pub source: String,
    /// The app updates through its own command; penjing does not run it on a restore.
    pub updater: bool,
    /// The commands this manifest makes penjing run later (version check, updater), to show before a restore.
    pub commands: Vec<String>,
    /// The app is on this machine (looked for without running anything the manifest names).
    pub present: bool,
}

/// Read a manifest from a snapshot. Runs nothing it names: a snapshot may come from another machine, and
/// its dry run is how the user looks at it.
pub fn recorded(toml: &str) -> Result<Recorded, String> {
    let m = Manifest::read(toml).map_err(|e| format!("the manifest has a mistake: {e}"))?;
    if m.id.is_empty() || m.id.contains(['/', '.', ' ', '\\']) || m.id.starts_with('-') {
        return Err(format!("id \"{}\" must be one word without / or dots", m.id));
    }
    names_ok(&m)?;
    for v in [&m.install.rpm, &m.install.deb, &m.install.flatpak].into_iter().flatten() {
        if !plain(v) {
            return Err(format!("\"{v}\" is not a package name"));
        }
    }
    let mut commands = vec![];
    if let Some(u) = &m.source.updater {
        commands.push(u.clone());
    }
    if let Some(c) = &m.install.version_cmd {
        commands.push(c.clone());
    }
    let source = if let Some(u) = &m.source.updater {
        format!("its updater command `{u}`")
    } else if let Some(g) = &m.source.github {
        format!("GitHub {g}")
    } else if let Some(f) = &m.source.feed {
        format!("{} ({})", f, m.source.format.as_deref().unwrap_or("feed"))
    } else {
        m.source.format.clone().unwrap_or_else(|| "no source".into())
    };
    let wrong_system = match (m.install.kind.as_str(), apt_system()) {
        ("rpm", true) => Some("it comes as an .rpm, and this system uses .deb".to_string()),
        ("deb", false) => Some("it comes as a .deb, and this system uses .rpm".to_string()),
        _ => None,
    };
    Ok(Recorded {
        wrong_system,
        updater: m.install.kind == "updater",
        commands,
        present: on_disk(&m),
        id: m.id,
        name: m.name,
        source,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_suggestion_names_its_source_and_owner() {
        let gh = "id = \"t3code\"\nname = \"T3 Code\"\n[source]\ngithub = \"pingdotgg/t3code\"\nasset = \".AppImage\"\n[install]\nkind = \"appimage\"\n";
        let o = origin(gh).unwrap();
        assert_eq!(
            (o.name.as_str(), o.source.as_str(), o.owner.as_str(), o.owner_link.as_str()),
            ("T3 Code", "GitHub releases of pingdotgg/t3code", "pingdotgg on GitHub", "https://github.com/pingdotgg")
        );
        let page = "id = \"w\"\nname = \"W\"\n[source]\nformat = \"page\"\nfeed = \"https://dl.example.com/linux/\"\nfile = \"w_{version}.rpm\"\n[install]\nkind = \"rpm\"\n";
        let o = origin(page).unwrap();
        assert_eq!((o.source.as_str(), o.owner.as_str()), ("the download page on dl.example.com", "dl.example.com"));
        let manual = "id = \"m\"\nname = \"M\"\n[source]\nformat = \"manual\"\n[install]\nkind = \"rpm\"\n";
        assert!(origin(manual).is_none(), "nothing to keep up to date: not suggested");
    }
}
