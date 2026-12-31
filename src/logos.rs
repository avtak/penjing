//! Logos of apps that are not on this computer yet, for Get apps and Add an app. Penjing carries none of them: each is
//! fetched once from its maker's own page (its project or organisation on GitHub) or from Flathub, over https, and kept in
//! `~/.cache/penjing/logos/`. An app that is here shows the icon it brought (icons.rs).

use crate::apps;
use crate::icons::{Roots, resolve};
use std::path::{Path, PathBuf};

/// The only places a logo comes from.
const HOSTS: [&str; 3] = ["https://raw.githubusercontent.com/", "https://github.com/", "https://dl.flathub.org/"];

fn folder() -> Option<PathBuf> {
    let cache = std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
    Some(cache.unwrap_or_else(|| apps::home().join(".cache")).join("penjing/logos"))
}

/// A name for the file: an app's ID, or "owner--project".
fn file_name(key: &str) -> Option<String> {
    let name: String = key.replace('/', "--").to_ascii_lowercase();
    let ok = |b: u8| b.is_ascii_alphanumeric() || b"._-".contains(&b);
    (!name.is_empty() && name.len() < 200 && !name.starts_with('.') && name.bytes().all(ok)).then_some(name)
}

/// The logo fetched before for `key`, as a picture the window can draw.
pub fn cached(roots: &Roots, key: &str) -> Option<PathBuf> {
    in_folder(roots, &folder()?, key)
}

fn in_folder(roots: &Roots, dir: &Path, key: &str) -> Option<PathBuf> {
    let name = file_name(key)?;
    let file = ["png", "svg"].iter().map(|e| dir.join(format!("{name}.{e}"))).find(|p| p.is_file())?;
    resolve(roots, file.to_str()?, None)
}

/// It was looked for in the last month and there was none.
fn none_lately(dir: &Path, name: &str) -> bool {
    let month = std::time::Duration::from_secs(30 * 86_400);
    let at = dir.join(format!("{name}.none")).metadata().and_then(|m| m.modified());
    at.is_ok_and(|t| t.elapsed().is_ok_and(|d| d < month))
}

/// Whether `fetch` would ask the network for this one.
pub fn missing(key: &str) -> bool {
    let (Some(dir), Some(name)) = (folder(), file_name(key)) else { return false };
    !["png", "svg"].iter().any(|e| dir.join(format!("{name}.{e}")).is_file()) && !none_lately(&dir, &name)
}

fn keep(key: &str, picture: Option<Vec<u8>>) -> bool {
    let (Some(dir), Some(name)) = (folder(), file_name(key)) else { return false };
    if std::fs::create_dir_all(&dir).is_err() {
        return false;
    }
    let Some((kind, bytes)) = picture.and_then(|b| Some((apps::square_kind(&b)?, b))) else {
        let _ = std::fs::write(dir.join(format!("{name}.none")), "");
        return false;
    };
    let _ = std::fs::remove_file(dir.join(format!("{name}.none")));
    std::fs::write(dir.join(format!("{name}.{kind}")), bytes).is_ok()
}

/// Fetches one logo from its link. True when there is one now.
fn fetch(key: &str, link: &str) -> bool {
    let picture = HOSTS
        .iter()
        .any(|h| link.starts_with(h))
        .then(|| folder().and_then(|d| apps::fetch_picture(link, &d)))
        .flatten();
    keep(key, picture)
}

/// Fetches the logos (key, link) that are missing, six at a time. How many came.
pub fn fetch_all(wanted: &[(String, String)]) -> usize {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let came = std::sync::atomic::AtomicUsize::new(0);
    let order = std::sync::atomic::Ordering::Relaxed;
    std::thread::scope(|s| {
        for _ in 0..6 {
            s.spawn(|| {
                while let Some((key, link)) = wanted.get(next.fetch_add(1, order)) {
                    if fetch(key, link) {
                        came.fetch_add(1, order);
                    }
                }
            });
        }
    });
    came.into_inner()
}

/// The logo of an app on Flathub: from the list Flatpak keeps here, else Flathub's own picture.
/// `link`: the picture its page there shows.
pub fn of_flathub(id: &str, link: Option<&str>) -> Option<PathBuf> {
    let roots = Roots::system();
    resolve(&roots, id, None).or_else(|| {
        if missing(id) {
            fetch(id, &link.map_or_else(|| flathub_link(id), String::from));
        }
        cached(&roots, id)
    })
}

/// The same address for nearly every app and for every processor (Kate has none there: tools/catalogue.py looks).
pub fn flathub_link(id: &str) -> String {
    format!("https://dl.flathub.org/repo/appstream/x86_64/icons/128x128/{id}.png")
}

/// The logo of a GitHub project ("owner/name") the user looks at in Add an app.
pub fn of_project(project: &str, app: &str) -> Option<PathBuf> {
    if missing(project) {
        keep(project, apps::project_logo(project, app, &folder()?));
    }
    cached(&Roots::system(), project)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_a_plain_file_name() {
        assert_eq!(file_name("Riff-Developers/riff").as_deref(), Some("riff-developers--riff"));
        assert_eq!(file_name("org.gimp.GIMP").as_deref(), Some("org.gimp.gimp"));
        for bad in ["", "../x", ".x", "a b", "a\nb"] {
            assert!(file_name(bad).is_none() || !file_name(bad).unwrap().contains('/'), "{bad:?}");
        }
        assert!(file_name("a b").is_none() && file_name("").is_none() && file_name("../x").is_none());
    }
}
