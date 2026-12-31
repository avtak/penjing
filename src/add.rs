//! `penjing add LINK|FILE`: what a link or a downloaded file leads to, shown first; `--write` saves or adds it.

use crate::{Args, apps, flathub, logos, repos, users_own};
use serde_json::{Value, json};

pub(crate) fn add(a: &Args) -> Result<bool, String> {
    let link = a.rest.iter().find(|x| !x.starts_with("--")).ok_or("add needs a link or a file: a GitHub repo, a download page, a \"latest\" link, an update feed, or a downloaded .rpm or .AppImage")?;
    let write = a.rest.iter().any(|x| x == "--write") || a.yes;
    if write {
        users_own("adding an app or a repository")?;
    }
    if let Some(id) = flathub::id_in_link(link) {
        return match flathub::look(&id) {
            Ok(o) => from_flathub(a, &o, write),
            Err(e) => not_found(a, &e),
        };
    }
    let file_only = a.rest.iter().any(|x| x == "--file-only");
    // A vendor with an official signed repository: that first, not a manifest. A link is matched by its address, a
    // downloaded .rpm or .deb by the package name (or homepage) in its header; nothing is fetched until the
    // repository is added. --file-only skips this, for installing just the file.
    let mut repo_note = None;
    let local = std::path::Path::new(link.strip_prefix("file://").unwrap_or(link));
    let from_file = !link.contains("://") || link.starts_with("file://");
    let canon = if from_file { std::fs::canonicalize(local).ok() } else { None };
    let vendor = if file_only {
        None
    } else if from_file {
        canon
            .as_deref()
            .and_then(repos::file_package)
            .and_then(|(name, ver, url)| repos::vendor_for_package(&name, &url).map(|v| (v, Some((name, ver)))))
    } else {
        repos::match_link(link).map(|v| (v, None))
    };
    if let Some((v, pkg)) = vendor {
        match repos::system()
            .ok_or_else(|| "this system has no dnf, apt or zypper".to_string())
            .and_then(|s| repos::resolve(&v, &s))
        {
            Ok(def) => {
                // From a file: the file stays the second choice, as the manifest drafted for it.
                let file_draft = match (&pkg, &canon) {
                    (Some(_), Some(p)) => apps::add(&p.to_string_lossy()).ok(),
                    _ => None,
                };
                return add_repo(a, &def, write, pkg, file_draft);
            }
            Err(why) => repo_note = Some(format!("{why}, so Penjing looks for another way to keep it up to date.")),
        }
    }
    let d = match apps::add(link) {
        Ok(mut d) => {
            d.notes.splice(0..0, repo_note);
            d
        }
        Err(e) => {
            let e = match repo_note {
                Some(n) => format!("{n} {e}"),
                None => e,
            };
            // An app that is only on Flathub, behind its GitHub page.
            if !from_file && let Some(o) = flathub::for_github(link) {
                return from_github_to_flathub(a, &o, write);
            }
            return not_found(a, &e);
        }
    };
    if a.json {
        let path = apps::manifest_path(&d.id);
        let icon = apps::project_of(&d.toml).and_then(|p| logos::of_project(&p, &d.id));
        say!(
            "{}",
            json!({"toml": d.toml, "id": d.id, "notes": d.notes, "installed": d.installed, "file": d.file, "path": path, "icon": icon})
        );
        return Ok(true);
    }
    for n in &d.notes {
        eprintln!("-> {n}");
    }
    say!("{}", d.toml);
    if !write {
        eprintln!(
            "Not saved. Check the lines above, then run again with --write to save it as {}.",
            apps::manifest_path(&d.id).display()
        );
        if d.file.is_some() {
            eprintln!("--write also installs the file, because the app is not installed yet.");
        }
        return Ok(true);
    }
    match apps::save(&d.toml, d.file.as_deref()) {
        Ok(msg) => {
            say!("{msg}");
            Ok(true)
        }
        Err(e) => {
            eprintln!("penjing: {e}");
            Ok(false)
        }
    }
}

fn not_found(a: &Args, why: &str) -> Result<bool, String> {
    if a.json {
        say!("{}", json!({ "error": why }));
    } else {
        eprintln!("penjing: {why}");
    }
    Ok(false)
}

/// An app's Flathub page: shown, and with --write installed after a yes.
fn from_flathub(a: &Args, o: &flathub::Offer, write: bool) -> Result<bool, String> {
    if a.json && !write {
        say!("{}", o.json());
        return Ok(true);
    }
    o.print();
    if !write {
        eprintln!("{}", o.next_step());
        return Ok(true);
    }
    o.install(a.yes)
}

/// The link was a GitHub project, and the app would come from another place. So this only shows it: installing takes
/// the link of its Flathub page, also with --write.
fn from_github_to_flathub(a: &Args, o: &flathub::Offer, write: bool) -> Result<bool, String> {
    from_flathub(a, o, false)?;
    Ok(!write)
}

fn add_repo(
    a: &Args,
    def: &repos::Def,
    write: bool,
    pkg: Option<(String, String)>,
    file: Option<apps::Draft>,
) -> Result<bool, String> {
    let mut draft = repos::draft(def);
    if let Some((name, ver)) = &pkg {
        let v = &def.vendor;
        let mut notes = vec![Value::from(format!(
            "This file is {}'s own package ({name} {ver}). Adding {}'s official repository installs the same app and keeps it up to date; installing only this file leaves it without updates.",
            v.name, v.name
        ))];
        notes.extend(draft["notes"].as_array().cloned().unwrap_or_default());
        draft["notes"] = Value::from(notes);
        // The second choice: the manifest drafted for the file, as `penjing add FILE` gives it (Save installs it).
        if let Some(f) = file {
            draft["toml"] = Value::from(f.toml);
            draft["file"] = json!(f.file);
            draft["path"] = json!(apps::manifest_path(&f.id));
            draft["file_installed"] = Value::from(f.installed);
        }
    }
    if a.json {
        say!("{draft}");
        return Ok(true);
    }
    for n in draft["notes"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        eprintln!("-> {n}");
    }
    let r = &draft["repo"];
    let s = |k: &str| r[k].as_str().unwrap_or("").to_string();
    say!("Vendor:      {} (official signed repository)", s("name"));
    say!("Repository:  {} {} {}", s("url"), s("suite"), s("components"));
    say!("Key:         {}", s("key_url"));
    say!("Fingerprint: {}", def.fingerprints.join(", "));
    say!("Package:     {}", s("package"));
    say!("File:        {}", s("file"));
    if !write {
        eprintln!(
            "Not added. Run `penjing repo add {}` (or this again with --write) to add it and install {}.",
            def.vendor.id, def.vendor.package
        );
        if pkg.is_some() {
            eprintln!(
                "To install only this file instead (no updates): penjing add {link} --file-only --write",
                link = a.rest.iter().find(|x| !x.starts_with("--")).map_or("FILE", String::as_str)
            );
        }
        return Ok(true);
    }
    repos::add(&def.vendor.id, true)
}
