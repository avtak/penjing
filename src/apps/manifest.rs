//! What an app's manifest says (APPS.md), where manifests are kept, and which of them count here.

use super::exec::home;
use super::presence::present;
use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Deserialize)]
pub(super) struct Manifest {
    /// From the built-in catalogue (the checkout's apps/, /usr/share/penjing/apps), not one the user added.
    #[serde(skip)]
    pub(super) builtin: bool,
    pub(super) id: String,
    pub(super) name: String,
    pub(super) source: Source,
    pub(super) install: Install,
    #[serde(default)]
    pub(super) process: Vec<String>,
    /// The app's own page, for "More info" (a GitHub source gives one by itself).
    pub(super) homepage: Option<String>,
    /// Also open if `pgrep -f` finds one of these anywhere in a command line (a helper process).
    #[serde(default)]
    pub(super) process_match: Vec<String>,
    /// A process whose command line has one of these is not "open" (Maia's --portal helper).
    #[serde(default)]
    pub(super) process_ignore: Vec<String>,
    /// What the vendor's ARM file needs instead; `read` puts it in place on an ARM computer.
    aarch64: Option<OnArm>,
}

/// The lines of a manifest that name a file for one processor, as they are on ARM.
#[derive(Deserialize)]
struct OnArm {
    asset: Option<String>,
    feed: Option<String>,
    file: Option<String>,
    url: Option<String>,
    from: Option<String>,
}

impl Manifest {
    /// A manifest as this computer needs it. Every manifest is read here, so none keeps the PC's files on ARM.
    pub(super) fn read(text: &str) -> Result<Manifest, String> {
        Manifest::read_on(text, std::env::consts::ARCH)
    }

    fn read_on(text: &str, arch: &str) -> Result<Manifest, String> {
        let mut m: Manifest = toml::from_str(text).map_err(|e| e.to_string())?;
        if let Some(arm) = m.aarch64.take().filter(|_| arch == "aarch64") {
            let put = |here: &mut Option<String>, new: Option<String>| {
                if new.is_some() {
                    *here = new;
                }
            };
            put(&mut m.source.asset, arm.asset);
            put(&mut m.source.feed, arm.feed);
            put(&mut m.source.file, arm.file);
            put(&mut m.source.url, arm.url);
            put(&mut m.install.from, arm.from);
        }
        Ok(m)
    }
}

#[derive(Deserialize)]
pub(super) struct Source {
    /// "owner/repo" on GitHub.
    pub(super) github: Option<String>,
    /// The asset whose name ends with this.
    pub(super) asset: Option<String>,
    /// Also count prereleases whose tag has "-<pre>." (nightly). The newest version wins.
    pub(super) pre: Option<String>,
    /// Or a vendor feed: its URL and its format ("electron": electron-updater's latest-linux.yml).
    pub(super) feed: Option<String>,
    pub(super) format: Option<String>,
    /// feed: the file in the feed whose name ends with this.
    pub(super) file: Option<String>,
    /// json: JSON pointers into the feed, and the download URL with {pointer} placeholders.
    pub(super) version: Option<String>,
    pub(super) url: Option<String>,
    /// json: pointer to a SHA-256, or else a response header of the download that gives its size.
    pub(super) sha256: Option<String>,
    pub(super) size_header: Option<String>,
    /// apt: the package name, the architecture (by itself this computer's: amd64 or arm64), and the signing key with
    /// its fingerprint.
    pub(super) package: Option<String>,
    pub(super) arch: Option<String>,
    /// apt: the distribution under dists/ (default "stable").
    pub(super) dist: Option<String>,
    pub(super) key_url: Option<String>,
    pub(super) key_fingerprint: Option<String>,
    /// Or an updater command that answers `--check` with "installed:" and "newest:" lines.
    pub(super) updater: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct Install {
    /// "appimage", "flatpak-bundle", or "updater".
    pub(super) kind: String,
    /// appimage: where the file goes.
    pub(super) path: Option<String>,
    /// appimage: the file that holds the installed tag.
    pub(super) version_file: Option<String>,
    /// appimage: a command name linked in ~/.local/bin.
    pub(super) link: Option<String>,
    /// flatpak-bundle: the app ID.
    pub(super) flatpak: Option<String>,
    /// tar: files to copy from the old install into the new one (an icon the menu entry points at).
    #[serde(default)]
    pub(super) keep: Vec<String>,
    /// deb-unpack, tar: the folder inside the archive to install at `path` (usr/lib/claude-desktop).
    pub(super) from: Option<String>,
    /// deb-unpack: the program inside `path` that `link` points to.
    pub(super) exec: Option<String>,
    /// Names the program had in older versions. Each becomes a link to `exec` in the new install, so a launcher
    /// or a ~/.local/bin link made for the old name keeps working (Antigravity 2.42.0 renamed `antigravity`
    /// to `antigravity-app`, 18.12.2026).
    #[serde(default)]
    pub(super) old_exec: Vec<String>,
    /// The version from an Electron app.asar (its package.json), e.g. "~/.local/share/x/resources/app.asar".
    pub(super) version_asar: Option<String>,
    /// rpm: the package name, for the installed version.
    pub(super) rpm: Option<String>,
    /// deb: the package name (Ubuntu, Debian), for the installed version.
    pub(super) deb: Option<String>,
    /// binary: prints the installed version; the last word counts (`maia -V` -> "maia 0.7.0").
    pub(super) version_cmd: Option<String>,
}

pub(super) fn expand(p: &str) -> PathBuf {
    match p.strip_prefix("~/") {
        Some(rest) => home().join(rest),
        None => PathBuf::from(p),
    }
}

fn search_path() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::env::var("PENJING_APPS_PATH")
        .map(|s| s.split(':').filter(|x| !x.is_empty()).map(PathBuf::from).collect())
        .unwrap_or_default();
    let cfg = crate::paths::config_home().unwrap_or_else(|| home().join(".config"));
    v.push(cfg.join("penjing/apps"));
    v.extend(catalogue_dirs());
    v
}

/// The built-in catalogue: manifests that ship with penjing. They apply only to apps already on this machine,
/// so a new user is never sent apps they did not choose (safety review and phase 5e, 16.11.2026).
fn catalogue_dirs() -> Vec<PathBuf> {
    crate::paths::under("apps")
}

/// What a manifest may name, whoever wrote it (a draft, a snapshot from another computer, the user): a command is one
/// plain name, and a path inside the download or the install stays inside it. `stage.join("/home/u/Documents")` is
/// that folder itself, and installing would have moved it away (review 20.12.2026).
pub(super) fn names_ok(m: &Manifest) -> Result<(), String> {
    let i = &m.install;
    for n in i.link.iter() {
        if !one_name(n) {
            return Err(format!("link \"{n}\" must be one plain name, without /"));
        }
    }
    let inside = |p: &str| {
        !p.is_empty()
            && Path::new(p)
                .components()
                .all(|c| matches!(c, std::path::Component::Normal(_) | std::path::Component::CurDir))
    };
    for (what, p) in i
        .from
        .iter()
        .map(|p| ("from", p))
        .chain(i.exec.iter().map(|p| ("exec", p)))
        .chain(i.keep.iter().map(|p| ("keep", p)))
    {
        if !inside(p) {
            return Err(format!("{what} \"{p}\" must be a path inside the app, without .. or a / at the start"));
        }
    }
    for (what, p) in i.path.iter().map(|p| ("path", p)).chain(i.version_file.iter().map(|p| ("version_file", p))) {
        let p = expand(p);
        if !p.is_absolute() || p.components().any(|c| c == std::path::Component::ParentDir) {
            return Err(format!("{what} \"{}\" must be a full path (~/...), without ..", p.display()));
        }
    }
    Ok(())
}

/// One file name: nothing that leads to another folder.
fn one_name(n: &str) -> bool {
    !n.is_empty() && n != "." && n != ".." && !n.contains('/')
}

pub(super) fn manifests() -> Vec<Manifest> {
    let mut out: Vec<Manifest> = vec![];
    let catalogue = catalogue_dirs();
    for dir in search_path() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        let mut files: Vec<PathBuf> =
            rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "toml")).collect();
        files.sort();
        for f in files {
            match std::fs::read_to_string(&f)
                .map_err(|e| e.to_string())
                .and_then(|t| Manifest::read(&t))
                .and_then(|m| names_ok(&m).map(|()| m))
            {
                Ok(mut m) if !out.iter().any(|o| o.id == m.id) => {
                    m.builtin = catalogue.contains(&dir);
                    if !m.builtin || present(&m) {
                        out.push(m);
                    }
                }
                Ok(_) => {}
                Err(e) => eprintln!("github-release: skipped {}: {e}", f.display()),
            }
        }
    }
    out
}

/// What this app's updates take care of, for `penjing coverage`: the package, the files, the command.
pub(super) fn covers(m: &Manifest) -> Vec<String> {
    let i = &m.install;
    let mut v: Vec<String> = [&i.rpm, &i.deb, &i.flatpak, &i.link].into_iter().flatten().cloned().collect();
    if let Some(p) = &i.path {
        let p = expand(p);
        v.extend(p.file_name().map(|f| f.to_string_lossy().into_owned()));
        v.push(p.to_string_lossy().into_owned());
    }
    if i.kind == "binary" || i.kind == "updater" {
        v.extend(m.process.iter().cloned());
    }
    v
}

pub(super) fn apps_dir() -> PathBuf {
    let cfg = crate::paths::config_home().unwrap_or_else(|| home().join(".config"));
    cfg.join("penjing/apps")
}

pub fn manifest_path(id: &str) -> PathBuf {
    apps_dir().join(format!("{id}.toml"))
}

/// For `penjing setup`: the user's own manifests (~/.config/penjing/apps) as written, by id.
pub fn user_manifests() -> Vec<(String, String)> {
    let Ok(rd) = std::fs::read_dir(apps_dir()) else { return vec![] };
    let mut files: Vec<PathBuf> =
        rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "toml")).collect();
    files.sort();
    files
        .into_iter()
        .filter_map(|f| {
            let text = std::fs::read_to_string(&f).ok()?;
            let m = Manifest::read(&text).ok()?;
            Some((m.id, text))
        })
        .collect()
}

/// The manifests penjing ships with, as written, by id: the ones in the first folder that has them win.
pub fn catalogue() -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![];
    for dir in catalogue_dirs() {
        let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "toml"))
            .collect();
        files.sort();
        for text in files.iter().filter_map(|f| std::fs::read_to_string(f).ok()) {
            if let Ok(m) = Manifest::read(&text)
                && names_ok(&m).is_ok()
                && !out.iter().any(|(id, _)| *id == m.id)
            {
                out.push((m.id, text));
            }
        }
    }
    out
}

/// A name handed to rpm, dpkg-query or flatpak: no options, no spaces.
pub(super) fn plain(s: &str) -> bool {
    !s.is_empty() && !s.starts_with('-') && s.chars().all(|c| c.is_ascii_alphanumeric() || "._+-@".contains(c))
}

#[cfg(test)]
mod tests {
    use super::super::own::recorded;
    use super::super::testing::tar_app;
    use super::*;

    #[test]
    fn a_manifest_stays_inside_the_app() {
        let ok = |more: &str| names_ok(&tar_app(more)).is_ok();
        assert!(ok("from = \".\"\npath = \"~/.local/opt/x\"\nkeep = [\"icon.png\"]\nlink = \"x\"\n"));
        assert!(ok("from = \"a b/c\"\n"));
        for bad in [
            "from = \"/home/u/Documents\"",
            "from = \"../x\"",
            "from = \"a/../../x\"",
            "from = \"\"",
            "keep = [\"../.bashrc\"]",
            "keep = [\"/etc/passwd\"]",
            "link = \"../share/x\"",
            "link = \"..\"",
            "link = \"\"",
            "path = \"~/../other\"",
            "path = \"relative\"",
            "version_file = \"~/a/../../b\"",
        ] {
            assert!(!ok(&format!("{bad}\n")), "{bad}");
        }
        let snap = "id = \"x\"\nname = \"X\"\n[source]\ngithub = \"o/x\"\n[install]\nkind = \"tar\"\nfrom = \"/home/u/Documents\"\npath = \"~/.local/opt/x\"\n";
        assert!(recorded(snap).is_err(), "a snapshot from another computer");
        // Every manifest that ships with penjing passes.
        for f in std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("apps")).unwrap().flatten() {
            let text = std::fs::read_to_string(f.path()).unwrap();
            for arch in ["x86_64", "aarch64"] {
                let m = Manifest::read_on(&text, arch).unwrap();
                assert!(names_ok(&m).is_ok(), "{} on {arch}", f.path().display());
            }
        }
    }

    #[test]
    fn an_arm_computer_gets_the_arm_files() {
        let text = "id = \"x\"\nname = \"X\"\n[source]\ngithub = \"o/x\"\nasset = \"-x64.tar.gz\"\n\
                    [install]\nkind = \"tar\"\nfrom = \"X-x64\"\npath = \"~/.local/opt/x\"\n\
                    [aarch64]\nasset = \"-arm64.tar.gz\"\nfrom = \"X-arm64\"\n";
        let parts = |arch: &str| {
            let m = Manifest::read_on(text, arch).unwrap();
            (m.source.asset.unwrap(), m.install.from.unwrap(), m.source.github.unwrap())
        };
        assert_eq!(parts("x86_64"), ("-x64.tar.gz".into(), "X-x64".into(), "o/x".into()));
        assert_eq!(parts("aarch64"), ("-arm64.tar.gz".into(), "X-arm64".into(), "o/x".into()), "the rest stays");
    }

    #[test]
    fn no_app_penjing_knows_names_a_pc_file_on_arm() {
        for f in std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("apps")).unwrap().flatten() {
            let m = Manifest::read_on(&std::fs::read_to_string(f.path()).unwrap(), "aarch64").unwrap();
            if ["spotifast", "bloodlust"].contains(&m.id.as_str()) {
                continue; // they come for the PC only, so on ARM there is no install to update
            }
            let s = &m.source;
            for v in [&s.asset, &s.feed, &s.file, &s.url, &s.arch, &m.install.from].into_iter().flatten() {
                assert!(!["x64", "x86_64", "amd64"].iter().any(|w| v.contains(w)), "{}: {v}", f.path().display());
            }
        }
    }
}
