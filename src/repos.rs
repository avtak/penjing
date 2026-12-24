//! Vendors that publish an official, signed package repository (repos/vendors.toml): `penjing add LINK` drafts one
//! when the link is the vendor's, `penjing repo add ID` adds it and installs the app from it, and from then on the
//! app updates with the system packages.
//!
//! The order of trust: the key is downloaded over https only, and must hold exactly the keys whose fingerprints
//! are pinned in the catalogue; the repository's signed metadata must verify with those keys; then the root helper
//! (`penjing-root add-repo`) checks the key again as root, against its own root-owned copy of the catalogue, writes
//! the repository in a fixed format and reads it once with the package manager. The package is installed through
//! PackageKit (plugins/system/pkcon_ask.py, which refuses a plan that removes packages), and is checked afterwards
//! with rpm or dpkg: exit codes are not proof.

use crate::apps::{cmd, home, pkcon_ask, private_dir, run_text};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const CATALOGUE: &str = include_str!("../repos/vendors.toml");
/// The helper's copy, root-owned (helper/install.sh). The helper adds only what it says.
const HELPER_CATALOGUE: &str = "/usr/local/share/penjing/vendors.toml";
const HELPER: &str = "/usr/local/libexec/penjing-root";
/// The largest key file penjing reads (the helper reads no more either).
const MAX_KEY: u64 = 262_144;

#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct Vendor {
    pub id: String,
    pub name: String,
    pub package: String,
    pub links: Vec<String>,
    #[serde(default)]
    pub repo: Vec<Repo>,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct Repo {
    pub pm: String,
    #[serde(default)]
    pub os: Vec<String>,
    pub url: String,
    #[serde(default)]
    pub suite: String,
    #[serde(default)]
    pub components: String,
    pub arch: Vec<String>,
    pub key_url: String,
    pub fingerprints: Vec<String>,
    /// dnf: "0" where dnf cannot read the metadata's signature (it is still checked once, with gpgv).
    #[serde(default)]
    pub repo_gpgcheck: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Catalogue {
    vendor: Vec<Vendor>,
}

fn parse(text: &str) -> Result<Vec<Vendor>, String> {
    toml::from_str::<Catalogue>(text).map(|c| c.vendor).map_err(|e| e.to_string())
}

/// The catalogue built into penjing (a test checks that it parses and is valid).
pub fn vendors() -> Vec<Vendor> {
    parse(CATALOGUE).unwrap_or_default()
}

/// This machine, as far as repositories go.
#[derive(Debug, Clone, Default)]
pub struct System {
    /// dnf, apt or zypper, in the helper's order (dnf5, dnf, apt-get, zypper).
    pub pm: String,
    /// /etc/os-release's ID and ID_LIKE.
    pub os: Vec<String>,
    /// UBUNTU_CODENAME, else VERSION_CODENAME.
    pub codename: String,
    /// `uname -m`, or dpkg's name for it on apt.
    pub machine: String,
    /// VERSION_ID, for dnf's $releasever.
    pub releasever: String,
}

fn on_path(prog: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::env::var_os("PATH").is_some_and(|p| {
        std::env::split_paths(&p)
            .any(|d| d.join(prog).metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0))
    })
}

fn os_release(text: &str) -> HashMap<String, String> {
    text.lines()
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.trim().to_string(), v.trim().trim_matches(|c| c == '"' || c == '\'').to_string()))
        .collect()
}

pub fn system() -> Option<System> {
    let pm = if on_path("dnf5") || on_path("dnf") {
        "dnf"
    } else if on_path("apt-get") {
        "apt"
    } else if on_path("zypper") {
        "zypper"
    } else {
        return None;
    };
    let rel = os_release(&std::fs::read_to_string("/etc/os-release").unwrap_or_default());
    let get = |k: &str| rel.get(k).cloned().unwrap_or_default();
    let mut os: Vec<String> = vec![get("ID")];
    os.extend(get("ID_LIKE").split_whitespace().map(String::from));
    os.retain(|x| !x.is_empty());
    let codename =
        [get("UBUNTU_CODENAME"), get("VERSION_CODENAME")].into_iter().find(|c| !c.is_empty()).unwrap_or_default();
    let machine = if pm == "apt" { run_text("dpkg", &["--print-architecture"]) } else { run_text("uname", &["-m"]) }
        .unwrap_or_default()
        .trim()
        .to_string();
    Some(System { pm: pm.into(), os, codename, machine, releasever: get("VERSION_ID") })
}

/// A vendor's repository for this system, {codename} filled in.
#[derive(Debug, Clone)]
pub struct Def {
    pub vendor: Vendor,
    pub pm: String,
    pub url: String,
    pub suite: String,
    pub components: String,
    pub machine: String,
    pub releasever: String,
    pub key_url: String,
    pub fingerprints: Vec<String>,
    /// dnf checks the metadata's signature on every refresh (false: only penjing, once, when adding).
    pub metadata_checked: bool,
}

impl Def {
    /// The file the helper writes (zypper writes its own, under this name).
    pub fn file(&self) -> String {
        let id = &self.vendor.id;
        match self.pm.as_str() {
            "dnf" => format!("/etc/yum.repos.d/penjing-{id}.repo"),
            "zypper" => format!("/etc/zypp/repos.d/penjing-{id}.repo"),
            _ => format!("/etc/apt/sources.list.d/penjing-{id}.sources"),
        }
    }
    pub fn key_file(&self) -> String {
        let id = &self.vendor.id;
        if self.pm == "apt" {
            format!("/etc/apt/keyrings/penjing-{id}.gpg")
        } else {
            format!("/etc/pki/rpm-gpg/penjing-{id}.asc")
        }
    }
}

/// The first repository of `v` that fits this system, or why there is none.
pub fn resolve(v: &Vendor, s: &System) -> Result<Def, String> {
    let fits: Vec<&Repo> = v.repo.iter().filter(|r| r.pm == s.pm).collect();
    if fits.is_empty() {
        let have: Vec<&str> = v.repo.iter().map(|r| r.pm.as_str()).collect();
        return Err(format!(
            "{} publishes an official repository for {} only, not for {}",
            v.name,
            have.join(" and "),
            s.pm
        ));
    }
    let r = fits
        .into_iter()
        .find(|r| r.os.is_empty() || r.os.iter().any(|o| s.os.contains(o)))
        .ok_or_else(|| format!("{}'s {} repository is not for this system ({})", v.name, s.pm, s.os.join(", ")))?;
    if !r.arch.contains(&s.machine) {
        return Err(format!("{}'s repository has no packages for this machine ({})", v.name, s.machine));
    }
    let needs = [&r.url, &r.suite, &r.key_url].iter().any(|x| x.contains("{codename}"));
    if needs && !(!s.codename.is_empty() && s.codename.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())) {
        return Err(format!(
            "{}'s repository is per release, and this system names no release (VERSION_CODENAME)",
            v.name
        ));
    }
    let fill = |x: &str| x.replace("{codename}", &s.codename);
    Ok(Def {
        vendor: v.clone(),
        pm: s.pm.clone(),
        url: fill(&r.url),
        suite: fill(&r.suite),
        components: r.components.clone(),
        machine: s.machine.clone(),
        releasever: s.releasever.clone(),
        key_url: fill(&r.key_url),
        fingerprints: r.fingerprints.clone(),
        metadata_checked: r.repo_gpgcheck != "0",
    })
}

/// The host (lowercase, no port) and the path's segments (lowercase) of an http(s) link.
fn split_link(link: &str) -> Option<(String, Vec<String>)> {
    let t = link.trim();
    let scheme = t.get(..8).unwrap_or(t).to_ascii_lowercase();
    let rest = if scheme.starts_with("https://") {
        &t[8..]
    } else if scheme.starts_with("http://") {
        &t[7..]
    } else {
        return None;
    };
    let rest = rest.split(['?', '#']).next().unwrap_or("");
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host = host.rsplit_once('@').map_or(host, |x| x.1); // user@host: the host is after the @
    let host = host.split(':').next().unwrap_or("").trim_end_matches('.').to_lowercase();
    if host.is_empty() {
        return None;
    }
    Some((host, path.split('/').filter(|s| !s.is_empty()).map(str::to_lowercase).collect()))
}

/// "host" matches the host and its subdomains; "host/a/b" also needs a and b to follow each other in the path.
fn pattern_matches(pattern: &str, host: &str, segs: &[String]) -> bool {
    let mut parts = pattern.split('/');
    let want = parts.next().unwrap_or("");
    if want.is_empty() || !(host == want || host.ends_with(&format!(".{want}"))) {
        return false;
    }
    let need: Vec<&str> = parts.filter(|s| !s.is_empty()).collect();
    need.is_empty() || segs.windows(need.len()).any(|w| w.iter().zip(&need).all(|(a, b)| a == b))
}

/// The vendor a pasted link belongs to.
pub fn match_link(link: &str) -> Option<Vendor> {
    let (host, segs) = split_link(link)?;
    vendors().into_iter().find(|v| v.links.iter().any(|p| pattern_matches(p, &host, &segs)))
}

/// The package name, version and homepage a downloaded .rpm or .deb declares, read from its header (nothing in it
/// runs). `path` must be absolute, so it can never read as an option.
pub fn file_package(path: &Path) -> Option<(String, String, String)> {
    let p = path.to_str().filter(|p| p.starts_with('/'))?;
    let lower = p.to_lowercase();
    if lower.ends_with(".rpm") {
        let out =
            run_text("rpm", &["-qp", "--nosignature", "--nodigest", "--qf", "%{NAME}\\n%{VERSION}\\n%{URL}\\n", p])?;
        let mut l = out.lines().map(str::trim);
        Some((l.next()?.to_string(), l.next().unwrap_or("").to_string(), l.next().unwrap_or("").to_string()))
    } else if lower.ends_with(".deb") {
        let out = run_text("dpkg-deb", &["-f", p, "Package", "Version", "Homepage"])?;
        let field =
            |k: &str| out.lines().find_map(|l| l.strip_prefix(k)).map(|v| v.trim().to_string()).unwrap_or_default();
        Some((field("Package:"), field("Version:"), field("Homepage:")))
    } else {
        None
    }
}

/// The vendor whose package this is: by its package name, else by the homepage it declares.
pub fn vendor_for_package(name: &str, url: &str) -> Option<Vendor> {
    if name.is_empty() {
        return None;
    }
    vendors().into_iter().find(|v| v.package == name).or_else(|| if url.is_empty() { None } else { match_link(url) })
}

/// The installed version of a package, from rpm or dpkg (never from what an installer said).
pub fn installed_version(pm: &str, package: &str) -> Option<String> {
    if pm == "apt" {
        let out = run_text("dpkg-query", &["-W", "-f", "${db:Status-Status} ${Version}", "--", package])?;
        out.strip_prefix("installed ").map(|v| v.trim().to_string())
    } else {
        run_text("rpm", &["-q", "--qf", "%{VERSION}", "--", package])
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    }
}

/// Whether the helper's repository file is there with this address (and, for apt, its keyring).
pub fn added(d: &Def) -> bool {
    let Ok(text) = std::fs::read_to_string(d.file()) else { return false };
    let line = if d.pm == "apt" { format!("URIs: {}", d.url) } else { format!("baseurl={}", d.url) };
    text.lines().any(|l| l.trim() == line) && Path::new(&d.key_file()).is_file()
}

/// An address as written in a repository file, compared loosely: no trailing "/", lowercase, $basearch and
/// $releasever filled in (dnf gives its own repositories with both filled in).
fn norm_url(u: &str, machine: &str, release: &str) -> String {
    u.trim().trim_end_matches('/').replace("$basearch", machine).replace("$releasever", release).to_lowercase()
}

/// The enabled repository addresses in one repository file, each with whether that entry makes the package manager
/// check signatures: dnf and zypper .repo (baseurl= in an enabled section; gpgcheck=1, or for zypper also no
/// gpgcheck line, its default), apt .list (deb lines; not [trusted=yes] or allow-insecure) and .sources (URIs: in a
/// stanza that is not Enabled: no; not Trusted: yes or Allow-Insecure: yes).
fn repo_urls(name: &str, text: &str, zypper: bool) -> Vec<(String, bool)> {
    let yes = |v: &str| {
        matches!(v.trim().trim_start_matches('=').trim().to_lowercase().as_str(), "1" | "yes" | "true" | "on")
    };
    let no = |v: &str| {
        matches!(v.trim().trim_start_matches('=').trim().to_lowercase().as_str(), "0" | "no" | "false" | "off")
    };
    let mut out = vec![];
    if name.ends_with(".repo") {
        // (urls, enabled, gpgcheck) per section
        let mut sec: (Vec<String>, bool, Option<bool>) = (vec![], true, None);
        let mut flush = |sec: &mut (Vec<String>, bool, Option<bool>)| {
            if sec.1 {
                let signed = sec.2.unwrap_or(zypper);
                out.extend(sec.0.drain(..).map(|u| (u, signed)));
            }
            *sec = (vec![], true, None);
        };
        for l in text.lines().map(str::trim) {
            if l.starts_with('[') {
                flush(&mut sec);
            } else if let Some(v) = l.strip_prefix("baseurl") {
                sec.0.extend(v.trim_start().trim_start_matches('=').split_whitespace().map(String::from));
            } else if let Some(v) = l.strip_prefix("enabled") {
                sec.1 = !no(v);
            } else if let Some(v) = l.strip_prefix("gpgcheck") {
                sec.2 = Some(yes(v));
            }
        }
        flush(&mut sec);
    } else if name.ends_with(".sources") {
        for stanza in text.split("\n\n") {
            let lines: Vec<&str> = stanza.lines().map(str::trim).filter(|l| !l.starts_with('#')).collect();
            let field = |k: &str| {
                lines.iter().find_map(|l| {
                    l.split_once(':').filter(|(a, _)| a.trim().eq_ignore_ascii_case(k)).map(|(_, b)| b.trim())
                })
            };
            if field("Enabled").is_some_and(no) {
                continue;
            }
            let signed = !field("Trusted").is_some_and(yes) && !field("Allow-Insecure").is_some_and(yes);
            if let Some(v) = field("URIs") {
                out.extend(v.split_whitespace().map(|u| (u.to_string(), signed)));
            }
        }
    } else {
        for l in text.lines().map(str::trim).filter(|l| l.starts_with("deb ")) {
            let mut w = l.split_whitespace().skip(1);
            let mut x = w.next();
            let mut signed = true;
            if x.is_some_and(|s| s.starts_with('[')) {
                loop {
                    let o = x.unwrap_or("").trim_matches(['[', ']']).to_lowercase();
                    if o == "trusted=yes" || o == "allow-insecure=yes" {
                        signed = false;
                    }
                    if x.is_none_or(|s| s.ends_with(']')) {
                        break;
                    }
                    x = w.next();
                }
                x = w.next();
            }
            out.extend(x.map(|u| (u.to_string(), signed)));
        }
    }
    out
}

/// Every repository file not written by penjing, with the enabled addresses in it (normalized) and whether each
/// is checked for signatures.
fn other_repo_files(d: &Def) -> Vec<RepoFile> {
    // dnf: ask dnf itself. Fedora ships third-party repositories (Google Chrome) in /usr/share/dnf5/repos.d,
    // disabled, and enables them through /etc/dnf/repos.override.d, so files alone miss them (17.11.2026).
    if d.pm == "dnf"
        && let Some(found) = dnf_enabled_repos(d)
    {
        return found;
    }
    let dirs: &[&str] = match d.pm.as_str() {
        "dnf" => &["/etc/yum.repos.d"],
        "zypper" => &["/etc/zypp/repos.d"],
        _ => &["/etc/apt/sources.list.d", "/etc/apt/sources.list"],
    };
    let mut out = vec![];
    for dir in dirs {
        let files: Vec<PathBuf> = match std::fs::read_dir(dir) {
            Ok(rd) => rd.flatten().map(|e| e.path()).collect(),
            Err(_) => vec![PathBuf::from(dir)],
        };
        for f in files {
            let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if name.starts_with("penjing-")
                || !(name.ends_with(".repo")
                    || name.ends_with(".list")
                    || name.ends_with(".sources")
                    || name == "sources.list")
            {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&f) else { continue };
            let urls = repo_urls(&name, &text, d.pm == "zypper")
                .into_iter()
                .map(|(u, signed)| (norm_url(&u, &d.machine, &d.releasever), signed))
                .collect();
            out.push((f.display().to_string(), urls));
        }
    }
    out
}

/// A repository file and its enabled addresses: (file, [(normalized URL, signatures checked)]).
type RepoFile = (String, Vec<(String, bool)>);

/// Enabled dnf repositories not written by penjing: (file, [(normalized base URL, package signatures checked)]).
/// None when dnf5 cannot answer, so the caller falls back to reading the files.
fn dnf_enabled_repos(d: &Def) -> Option<Vec<RepoFile>> {
    let o = std::process::Command::new("dnf5")
        .args(["-q", "repo", "info", "--enabled", "--json"])
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    if !o.status.success() {
        return None;
    }
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).ok()?;
    let mut out = vec![];
    for r in v.as_array()? {
        let file = r["repo_file_path"].as_str().unwrap_or("").to_string();
        if std::path::Path::new(&file).file_name().is_some_and(|n| n.to_string_lossy().starts_with("penjing-")) {
            continue;
        }
        let signed = r["pkg_gpgcheck"].as_bool().unwrap_or(false);
        let urls = r["base_url"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|u| u.as_str())
            .map(|u| (norm_url(u, &d.machine, &d.releasever), signed))
            .collect();
        out.push((file, urls));
    }
    Some(out)
}

fn url_host(u: &str) -> &str {
    u.strip_prefix("https://").or_else(|| u.strip_prefix("http://")).unwrap_or(u).split('/').next().unwrap_or("")
}

/// A repository file not written by penjing that already has this repository (the vendor's own, say), and whether
/// it makes the package manager check signatures. One that does not is never used to install (safety review).
pub fn existing(d: &Def) -> Option<(String, bool)> {
    existing_in(&other_repo_files(d), d)
}

fn existing_in(files: &[RepoFile], d: &Def) -> Option<(String, bool)> {
    let want = norm_url(&d.url, &d.machine, &d.releasever);
    let with = |signed: bool| {
        files
            .iter()
            .find(|(_, urls)| urls.iter().any(|(u, s)| *u == want && *s == signed))
            .map(|(f, _)| (f.clone(), signed))
    };
    with(true).or_else(|| with(false))
}

/// The files not written by penjing that name a repository on the vendor's server.
fn vendor_files(d: &Def) -> Vec<String> {
    let want = norm_url(&d.url, &d.machine, &d.releasever);
    let host = url_host(&want);
    other_repo_files(d)
        .into_iter()
        .filter(|(_, urls)| urls.iter().any(|(u, _)| url_host(u) == host))
        .map(|(f, _)| f)
        .collect()
}

/// Whether the root helper is installed (root-owned), and whether its catalogue is the same as penjing's.
fn helper_state() -> (bool, bool) {
    use std::os::unix::fs::MetadataExt;
    let ok = std::fs::symlink_metadata(HELPER).is_ok_and(|m| m.is_file() && m.uid() == 0);
    let same = std::fs::read_to_string(HELPER_CATALOGUE).is_ok_and(|t| t == CATALOGUE);
    (ok, same)
}

/// The root helper is installed: it adds the repositories.
pub fn helper_here() -> bool {
    helper_state().0
}

/// Its own copy of the vendors' list is this penjing's: it knows every repository on it.
pub fn helper_current() -> bool {
    helper_state().1
}

fn install_cmd() -> String {
    crate::paths::helper_install_cmd()
}

/// `penjing add LINK --json` for a vendor's repository.
pub fn draft(d: &Def) -> Value {
    let v = &d.vendor;
    let have = installed_version(&d.pm, &v.package);
    let there = added(d);
    let mut notes = vec![format!(
        "{} publishes an official signed repository. Penjing checks its signing key against the fingerprint pinned in Penjing, adds it as {}, and installs {} from it. After that, {} updates with System packages.",
        v.name,
        d.file(),
        v.package,
        v.name
    )];
    let found = if there { None } else { existing(d) };
    // A file with this repository but no signature check is never installed through, and penjing adds no second
    // copy next to it: the user fixes or removes it first.
    let blocked = found.as_ref().filter(|(_, signed)| !signed).map(|(f, _)| unchecked_msg(v, f));
    let other = found.as_ref().filter(|(_, signed)| *signed).map(|(f, _)| f.clone());
    if let Some(b) = &blocked {
        notes[0] = b.clone();
    }
    if let Some(f) = &other {
        notes[0] = format!(
            "{}'s official repository is set up already, in {f} (not by Penjing), so {} updates with System packages. Nothing to add.",
            v.name, v.package
        );
        if have.is_none() {
            notes.push(format!("Penjing installs {} from it.", v.package));
        }
    }
    let (helper, same) = helper_state();
    if (other.is_some() || blocked.is_some()) && !there {
        // the helper is not needed
    } else if !helper {
        notes.push(format!(
            "The root helper adds the repository, and it is not installed. Run once in a terminal: {}",
            install_cmd()
        ));
    } else if !same {
        notes.push(format!("The root helper does not have this Penjing's list of vendors yet, so it may refuse. Run again in a terminal: {}", install_cmd()));
    }
    match (there, &have) {
        (true, Some(ver)) => {
            notes
                .push(format!("Added already, and {} {ver} is installed: it updates with System packages.", v.package));
        }
        (true, None) => notes.push("The repository is added already; Penjing installs the app from it.".into()),
        (false, Some(ver)) if other.is_none() => {
            notes.push(format!("{} {ver} is installed already; adding the repository keeps it up to date.", v.package));
        }
        _ => {}
    }
    json!({
        "repo": {
            "id": v.id, "name": v.name, "package": v.package, "pm": d.pm, "url": d.url, "suite": d.suite,
            "components": d.components, "arch": d.machine, "key_url": d.key_url, "fingerprints": d.fingerprints,
            "file": d.file(), "key_file": d.key_file(), "added": there, "installed": have.is_some(), "version": have,
            "existing": other.as_ref().or(found.as_ref().map(|(f, _)| f)), "blocked": blocked, "metadata_checked": d.metadata_checked,
        },
        "id": v.id, "notes": notes, "installed": (there || other.is_some()) && have.is_some(),
    })
}

fn unchecked_msg(v: &Vendor, f: &str) -> String {
    format!(
        "{f} has {}'s repository with its signature check turned off (gpgcheck=0, or trusted=yes). Penjing does not install through it, and adds no second copy beside it. Turn the check on there, or remove that file, then try again.",
        v.name
    )
}

/// The fingerprints of the primary keys in `gpg --with-colons` output, uppercase and sorted.
pub fn primary_fprs(colons: &str) -> Vec<String> {
    let mut out = vec![];
    let mut want = false;
    for l in colons.lines() {
        if l.starts_with("sec:") || l.starts_with("ssb:") {
            out.push("SECRET KEY".to_string()); // matches no pin: a key file never holds a secret key
        } else if l.starts_with("pub:") {
            if matches!(l.split(':').nth(1), Some("r" | "e")) {
                out.push("REVOKED OR EXPIRED KEY".to_string());
            }
            want = true;
        } else if l.starts_with("sub:") || l.starts_with("sec:") || l.starts_with("ssb:") {
            want = false;
        } else if want && l.starts_with("fpr:") {
            out.push(l.split(':').nth(9).unwrap_or("").to_uppercase());
            want = false;
        }
    }
    out.sort();
    out
}

/// True when `found` is exactly the pinned set: no key missing, none extra.
pub fn same_keys(found: &[String], pinned: &[String]) -> bool {
    let mut p: Vec<String> = pinned.iter().map(|x| x.to_uppercase()).collect();
    p.sort();
    let mut f = found.to_vec();
    f.sort();
    !p.is_empty() && f == p
}

fn gpg(gnupg: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let o = Command::new("gpg")
        .args(["--batch", "--no-tty", "--quiet"])
        .args(args)
        .env("GNUPGHOME", gnupg)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|e| format!("gpg: {e} (Penjing needs gpg to check signing keys)"))?;
    if o.status.success() { Ok(o.stdout) } else { Err(format!("gpg {} failed", args.first().unwrap_or(&""))) }
}

fn fetch(url: &str, dest: &Path) -> Result<(), String> {
    if !url.starts_with("https://") {
        return Err(format!("{url} is not https. Stopping."));
    }
    let st = cmd("curl")
        .args(["-fsSL", "-m", "60", "--max-filesize", "67108864", "-o"])
        .arg(dest)
        .arg(url)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("curl: {e}"))?;
    if st.success() { Ok(()) } else { Err(format!("could not download {url}")) }
}

/// Download the key, check it holds exactly the pinned keys, and check the repository's signed metadata with them.
fn check_before(d: &Def, work: &Path) -> Result<PathBuf, String> {
    let gnupg = work.join("gnupg");
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new().mode(0o700).create(&gnupg).map_err(|e| format!("{}: {e}", gnupg.display()))?;
    }
    // An empty common.conf: gpg starts no keyboxd daemon for this throwaway home.
    std::fs::write(gnupg.join("common.conf"), "").map_err(|e| e.to_string())?;
    let key = work.join("key");
    eprintln!("Downloading the signing key: {}", d.key_url);
    fetch(&d.key_url, &key)?;
    if std::fs::metadata(&key).map_err(|e| e.to_string())?.len() > MAX_KEY {
        return Err("the key file is too large to be a signing key. Stopping.".into());
    }
    let shown = gpg(&gnupg, &["--show-keys", "--with-colons", &key.to_string_lossy()])?;
    let found = primary_fprs(&String::from_utf8_lossy(&shown));
    if !same_keys(&found, &d.fingerprints) {
        return Err(format!(
            "{}'s signing key is not the one pinned in Penjing. Expected {}, the file holds {}. Nothing changed.",
            d.vendor.name,
            d.fingerprints.join(", "),
            if found.is_empty() { "no key".to_string() } else { found.join(", ") }
        ));
    }
    eprintln!("Key fingerprint {} matches.", d.fingerprints.join(", "));
    gpg(&gnupg, &["--import", &key.to_string_lossy()])?;
    let fprs: Vec<&str> = d.fingerprints.iter().map(String::as_str).collect();
    let ring = gpg(&gnupg, &[&["--export"][..], &fprs].concat())?;
    let ring_path = work.join("ring.gpg");
    std::fs::write(&ring_path, ring).map_err(|e| e.to_string())?;
    // The metadata as the package manager will see it, signed with exactly those keys.
    let (data, sig) = if d.pm == "apt" {
        let base = d.url.trim_end_matches('/');
        let dir =
            if d.components.is_empty() { format!("{base}/{}", d.suite) } else { format!("{base}/dists/{}/", d.suite) };
        // InRelease, or Release with Release.gpg when there is no InRelease (apt takes either).
        if fetch(&format!("{dir}InRelease"), &work.join("probe")).is_ok() {
            (format!("{dir}InRelease"), None)
        } else {
            (format!("{dir}Release"), Some(format!("{dir}Release.gpg")))
        }
    } else {
        let base = d.url.replace("$basearch", &d.machine).replace("$releasever", &d.releasever);
        let base = base.trim_end_matches('/');
        (format!("{base}/repodata/repomd.xml"), Some(format!("{base}/repodata/repomd.xml.asc")))
    };
    eprintln!("Checking the repository's signature: {data}");
    fetch(&data, &work.join("meta"))?;
    let mut gpgv = Command::new("gpgv");
    gpgv.env("GNUPGHOME", &gnupg).arg("--keyring").arg(&ring_path);
    if let Some(s) = sig {
        fetch(&s, &work.join("meta.asc"))?;
        gpgv.arg(work.join("meta.asc")).arg(work.join("meta"));
    } else {
        gpgv.arg("--output").arg(work.join("meta.out")).arg(work.join("meta"));
    }
    let ok = gpgv.stdout(Stdio::null()).stderr(Stdio::null()).status().map_err(|e| format!("gpgv: {e}"))?.success();
    if !ok {
        return Err(format!("{data} is not signed by {}'s pinned key. Nothing changed.", d.vendor.name));
    }
    Ok(key)
}

pub fn ask(question: &str) -> bool {
    use std::io::IsTerminal;
    if !std::io::stdin().is_terminal() {
        return false;
    }
    eprint!("{question} [y/N] ");
    let mut line = String::new();
    let _ = std::io::stdin().read_line(&mut line);
    matches!(line.trim(), "y" | "Y" | "yes")
}

fn pkexec(args: &[&str]) -> Result<bool, String> {
    let st = Command::new("pkexec")
        .arg(HELPER)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::from(std::io::stderr()))
        .status()
        .map_err(|e| format!("pkexec: {e}"))?;
    Ok(st.success())
}

fn find(id: &str) -> Result<(System, Def), String> {
    let s = system().ok_or("Penjing adds repositories with dnf, apt or zypper, and this system has none of them")?;
    let v = vendors()
        .into_iter()
        .find(|v| v.id == id)
        .ok_or_else(|| format!("{id} is not in Penjing's list of vendors (penjing repo list)"))?;
    let d = resolve(&v, &s)?;
    Ok((s, d))
}

/// `penjing repo add ID`: the key, the repository, then the app; each checked after.
pub fn add(id: &str, yes: bool) -> Result<bool, String> {
    let (s, d) = find(id)?;
    let v = &d.vendor;
    let have_pkg = installed_version(&s.pm, &v.package);
    let found = if added(&d) { None } else { existing(&d) };
    if let Some((f, false)) = &found {
        return Err(unchecked_msg(v, f));
    }
    let other = found.map(|(f, _)| f);
    if let Some(f) = &other {
        eprintln!("{}'s official repository is set up already, in {f} (not by Penjing): nothing to add.", v.name);
    }
    if (added(&d) || other.is_some()) && have_pkg.is_some() {
        println!("{} is installed, and its repository is there: it updates with System packages.", v.package);
        return Ok(true);
    }
    if !added(&d) && other.is_none() {
        if !add_repository(&d, yes)? {
            return Ok(false);
        }
    } else if !yes && !ask(&format!("Install {} from it?", v.package)) {
        println!("Nothing changed. Run again with -y to install it without asking.");
        return Ok(false);
    }
    if have_pkg.is_none() {
        install_package(&s.pm, &d)?;
    }
    say_where_from(&s.pm, &d);
    Ok(true)
}

/// Adds the vendor's repository with the root helper, after the question. False: the user said no.
fn add_repository(d: &Def, yes: bool) -> Result<bool, String> {
    let v = &d.vendor;
    if !helper_state().0 {
        return Err(format!(
            "the root helper adds the repository, and it is not installed. Run once: {}",
            install_cmd()
        ));
    }
    eprintln!(
        "{}: official signed repository {}\n  key {} ({})\n  as {}",
        v.name,
        d.url,
        d.key_url,
        d.fingerprints.join(", "),
        d.file()
    );
    if !yes && !ask(&format!("Add it and install {}?", v.package)) {
        println!("Nothing changed. Run again with -y to add it without asking.");
        return Ok(false);
    }
    let parent = home().join(".local/state/penjing/repos");
    let work = private_dir(&parent, "key-")?;
    let result = (|| {
        let work = std::fs::canonicalize(&work).map_err(|e| e.to_string())?;
        let key = check_before(d, &work)?;
        eprintln!("Adding the repository (the password dialog asks) ...");
        let fprs = d.fingerprints.join(",");
        if !pkexec(&["add-repo", &v.id, &d.url, &fprs, &key.to_string_lossy()])? {
            return Err("the root helper did not add the repository (see above, or the password dialog was closed). Nothing changed.".to_string());
        }
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&work);
    result?;
    // Check after: the helper's word is not proof.
    if !added(d) {
        return Err(format!("{} is not there after the helper said it added it. Stopping.", d.file()));
    }
    eprintln!("Added {}.", d.file());
    Ok(true)
}

/// Installs the vendor's package from the repository that is there now.
fn install_package(pm: &str, d: &Def) -> Result<(), String> {
    let v = &d.vendor;
    let before = vendor_files(d);
    eprintln!("Installing {} from it ...", v.package);
    let _ = pkcon_ask(&["refresh"]);
    let _ = pkcon_ask(&["install", &v.package]);
    if installed_version(pm, &v.package).is_none() {
        return Err(format!(
            "{} did not install (see above). The repository stays, so you can try again; penjing repo remove {} takes it out.",
            v.package, v.id
        ));
    }
    // Some vendors' packages add their own repository file when installed (Chrome, Edge, VS Code, 1Password
    // may). Two apt sources for the same address with different keyrings stop apt altogether ("Conflicting
    // values set for option Signed-By", Ubuntu container, 17.11.2026), so then penjing's copy goes.
    if added(d) {
        let new: Vec<String> = vendor_files(d).into_iter().filter(|f| !before.contains(f)).collect();
        if d.pm == "apt" && existing(d).is_some() {
            eprintln!(
                "{} added its own source for the same address ({}). apt stops when two sources name one address with different keys, so Penjing takes its copy out (the password dialog asks again); the vendor's file keeps {} updated.",
                v.package,
                new.join(", "),
                v.name
            );
            if !pkexec(&["remove-repo", &v.id])? || Path::new(&d.file()).exists() {
                return Err(format!(
                    "{} is installed, but apt cannot read its sources until one of the two goes. Run: penjing repo remove {}",
                    v.package, v.id
                ));
            }
        } else if !new.is_empty() {
            eprintln!(
                "Note: {} also added its own repository file ({}). Updates come from either; `penjing repo remove {}` leaves only the vendor's.",
                v.package,
                new.join(", "),
                v.id
            );
        }
    }
    Ok(())
}

fn say_where_from(pm: &str, d: &Def) {
    let v = &d.vendor;
    let ver = installed_version(pm, &v.package).unwrap_or_default();
    // Where the installed version came from: a package of that name in another enabled repository (the
    // distribution's, say) would satisfy "installed" too (safety review).
    match installed_from(d) {
        Origin::Ours => {
            println!(
                "{} {ver} is installed from its official repository. It now updates with System packages.",
                v.name
            );
        }
        Origin::Elsewhere(from) => println!(
            "{} {ver} is installed, but not from {}'s repository ({from}). Its official repository is set up; updates come from whichever repository has the newest version.",
            v.package, v.name
        ),
        Origin::Unknown => println!(
            "{} {ver} is installed, and its official repository is set up: it updates with System packages.",
            v.package
        ),
    }
}

enum Origin {
    Ours,
    Elsewhere(String),
    Unknown,
}

/// Which repository the installed package came from: dnf records it; apt's policy lists the sources that have the
/// installed version; zypper lists it as installed ("i") in a repository that has that version.
fn installed_from(d: &Def) -> Origin {
    let pkg = d.vendor.package.as_str();
    let ours = format!("penjing-{}", d.vendor.id);
    match d.pm.as_str() {
        "dnf" => {
            let Some(out) = run_text("dnf", &["-q", "repoquery", "--installed", "--qf", "%{from_repo}\\n", pkg]) else {
                return Origin::Unknown;
            };
            let from = out.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").to_string();
            let theirs = existing(d).and_then(|(f, _)| std::fs::read_to_string(f).ok()).unwrap_or_default();
            let vendor_ids: Vec<String> = theirs
                .lines()
                .filter_map(|l| l.trim().strip_prefix('[')?.strip_suffix(']').map(String::from))
                .collect();
            if from.is_empty() {
                Origin::Unknown
            } else if from == ours || vendor_ids.contains(&from) {
                Origin::Ours
            } else {
                Origin::Elsewhere(from)
            }
        }
        "apt" => {
            let Some(out) = run_text("apt-cache", &["policy", pkg]) else { return Origin::Unknown };
            let want = norm_url(&d.url, &d.machine, &d.releasever);
            let mut inside = false;
            let mut sources = vec![];
            for l in out.lines() {
                let t = l.trim_start();
                if t.starts_with("*** ") {
                    inside = true;
                } else if inside && l.len() - t.len() <= 5 {
                    break; // the next version
                } else if inside {
                    sources.push(t.split_whitespace().nth(1).unwrap_or("").to_string());
                }
            }
            if sources.iter().any(|u| norm_url(u, &d.machine, &d.releasever) == want) {
                Origin::Ours
            } else if sources.iter().all(|u| u.starts_with('/')) {
                Origin::Elsewhere("installed, but in no repository now".into())
            } else {
                Origin::Elsewhere(sources.into_iter().filter(|u| !u.starts_with('/')).collect::<Vec<_>>().join(", "))
            }
        }
        "zypper" => {
            match run_text("zypper", &["-n", "-q", "search", "-s", "-r", &ours, "--match-exact", "-t", "package", pkg])
            {
                Some(out) if out.lines().any(|l| l.starts_with('i')) => Origin::Ours,
                Some(_) => Origin::Elsewhere("a version not in Penjing's repository".into()),
                None => Origin::Unknown,
            }
        }
        _ => Origin::Unknown,
    }
}

/// `penjing repo remove ID`: the repository goes; the app stays.
pub fn remove(id: &str) -> Result<bool, String> {
    if !id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') || id.is_empty() {
        return Err(format!("not a repository id: {id}"));
    }
    if !helper_state().0 {
        return Err(format!(
            "the root helper removes the repository, and it is not installed. Run once: {}",
            install_cmd()
        ));
    }
    if !pkexec(&["remove-repo", id])? {
        return Err("the root helper did not remove it (see above, or the password dialog was closed).".into());
    }
    let left: Vec<String> = [
        format!("/etc/yum.repos.d/penjing-{id}.repo"),
        format!("/etc/zypp/repos.d/penjing-{id}.repo"),
        format!("/etc/apt/sources.list.d/penjing-{id}.sources"),
        format!("/etc/apt/keyrings/penjing-{id}.gpg"),
        format!("/etc/pki/rpm-gpg/penjing-{id}.asc"),
    ]
    .into_iter()
    .filter(|f| Path::new(f).exists())
    .collect();
    if !left.is_empty() {
        return Err(format!("still there: {}", left.join(" ")));
    }
    println!("penjing-{id} is removed. The app stays installed, without updates from it.");
    Ok(true)
}

/// `penjing repo list`.
pub fn list(as_json: bool) -> Result<bool, String> {
    let s = system();
    // The same for every vendor, and dnf takes a second to say it: asked once.
    let files = std::cell::OnceCell::new();
    let rows: Vec<Value> = vendors()
        .iter()
        .map(|v| {
            let def = s.as_ref().ok_or_else(|| "no dnf, apt or zypper here".to_string()).and_then(|s| resolve(v, s));
            match def {
                Ok(d) => {
                    let have = installed_version(&d.pm, &v.package);
                    let there = existing_in(files.get_or_init(|| other_repo_files(&d)), &d);
                    json!({"id": v.id, "name": v.name, "package": v.package, "available": true, "url": d.url,
                           "fingerprints": d.fingerprints, "file": d.file(), "added": added(&d), "existing": there.map(|(f, _)| f),
                           "installed": have.is_some(), "version": have})
                }
                Err(why) => json!({"id": v.id, "name": v.name, "package": v.package, "available": false, "why": why}),
            }
        })
        .collect();
    if as_json {
        println!("{}", json!({ "vendors": rows }));
        return Ok(true);
    }
    for r in rows {
        let st = if r["available"] != json!(true) {
            format!("not here: {}", r["why"].as_str().unwrap_or(""))
        } else {
            match (r["added"] == json!(true), r["version"].as_str()) {
                (false, v) if r["existing"].is_string() => {
                    format!(
                        "set up in {}{}",
                        r["existing"].as_str().unwrap_or(""),
                        v.map(|v| format!(", {v} installed")).unwrap_or_default()
                    )
                }
                (true, Some(v)) => format!("added, {v} installed"),
                (true, None) => "added".into(),
                (false, Some(v)) => format!("{v} installed, repository not added"),
                (false, None) => r["url"].as_str().unwrap_or("").to_string(),
            }
        };
        println!("{:<16} {:<26} {}", r["id"].as_str().unwrap_or(""), r["name"].as_str().unwrap_or(""), st);
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sys(pm: &str, os: &[&str], codename: &str, machine: &str) -> System {
        System {
            pm: pm.into(),
            os: os.iter().map(std::string::ToString::to_string).collect(),
            codename: codename.into(),
            machine: machine.into(),
            releasever: "45".into(),
        }
    }

    fn id_ok(s: &str) -> bool {
        !s.is_empty()
            && s.len() <= 41
            && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            && !s.starts_with('-')
    }

    /// The same rule as the helper's: https, then a host, then a plain path ($ for dnf's variables).
    fn url_ok(u: &str) -> bool {
        let Some(rest) = u.strip_prefix("https://") else { return false };
        let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
        !host.is_empty()
            && host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
            && path.bytes().all(|b| b.is_ascii_alphanumeric() || b"._~/$-".contains(&b))
    }

    #[test]
    fn catalogue_parses_and_is_valid() {
        let vs = parse(CATALOGUE).expect("repos/vendors.toml parses");
        assert!(vs.len() >= 10);
        let mut ids = std::collections::HashSet::new();
        for v in &vs {
            assert!(id_ok(&v.id), "{}: bad id", v.id);
            assert!(ids.insert(v.id.clone()), "{}: twice", v.id);
            assert!(
                !v.name.is_empty()
                    && v.name.len() <= 61
                    && v.name.chars().all(|c| c.is_ascii_alphanumeric() || " ().+-".contains(c)),
                "{}: name",
                v.id
            );
            assert!(
                v.package.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"+.-".contains(&b)),
                "{}: package",
                v.id
            );
            assert!(!v.links.is_empty(), "{}: links", v.id);
            for l in &v.links {
                assert!(
                    l == &l.to_lowercase() && !l.contains("://") && l.split('/').next().unwrap().contains('.'),
                    "{}: link {l}",
                    v.id
                );
            }
            assert!(!v.repo.is_empty(), "{}: no repository", v.id);
            for r in &v.repo {
                assert!(["dnf", "apt", "zypper"].contains(&r.pm.as_str()), "{}: pm {}", v.id, r.pm);
                let filled = r.url.replace("{codename}", "noble");
                assert!(url_ok(&filled), "{}: url {}", v.id, r.url);
                assert!(url_ok(&r.key_url.replace("{codename}", "noble")), "{}: key_url {}", v.id, r.key_url);
                assert!(!r.fingerprints.is_empty() && r.fingerprints.len() <= 8, "{}: fingerprints", v.id);
                for f in &r.fingerprints {
                    assert!(
                        f.len() == 40 && f.bytes().all(|b| b.is_ascii_digit() || (b'A'..=b'F').contains(&b)),
                        "{}: fingerprint {f}",
                        v.id
                    );
                }
                assert!(!r.arch.is_empty(), "{}: arch", v.id);
                assert!(
                    ["", "0", "1"].contains(&r.repo_gpgcheck.as_str()) && (r.repo_gpgcheck.is_empty() || r.pm == "dnf"),
                    "{}: repo_gpgcheck",
                    v.id
                );
                if r.pm == "apt" {
                    assert!(!r.suite.is_empty(), "{}: apt needs a suite", v.id);
                    assert!(
                        r.components.is_empty() == r.suite.ends_with('/'),
                        "{}: a flat suite ends with / and has no components",
                        v.id
                    );
                    assert!(!r.url.contains('$'), "{}: apt does not expand $ variables", v.id);
                    assert!(r.arch.iter().all(|a| !a.contains('_')), "{}: dpkg names (amd64), not x86_64", v.id);
                } else {
                    assert!(r.suite.is_empty() && r.components.is_empty(), "{}: suite is for apt", v.id);
                    assert!(r.arch.iter().all(|a| a != "amd64"), "{}: uname names (x86_64), not amd64", v.id);
                }
                let chars =
                    |s: &str| s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"./- {}".contains(&b));
                assert!(chars(&r.suite) && chars(&r.components), "{}: suite or components", v.id);
            }
        }
    }

    /// The helper reads the catalogue with awk, line by line: it must keep to the subset it understands.
    #[test]
    fn catalogue_keeps_to_the_helpers_subset() {
        for (n, l) in CATALOGUE.lines().enumerate() {
            let ok = l.is_empty()
                || l.starts_with('#')
                || l == "[[vendor]]"
                || l == "[[vendor.repo]]"
                || l.split_once(" = ").is_some_and(|(k, v)| {
                    k.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
                        && !v.contains('\\')
                        && !v.contains('\'')
                        && !v.contains('#')
                        && ((v.starts_with('"') && v.ends_with('"') && v.matches('"').count() == 2)
                            || (v.starts_with('[') && v.ends_with(']')))
                });
            assert!(ok, "repos/vendors.toml line {}: outside the helper's subset: {l}", n + 1);
        }
    }

    #[test]
    fn links_match_their_vendor_only() {
        let m = |l: &str| match_link(l).map(|v| v.id);
        assert_eq!(m("https://anydesk.com/en/downloads/linux").as_deref(), Some("anydesk"));
        assert_eq!(m("https://rpm.anydesk.com/howto.html").as_deref(), Some("anydesk"));
        assert_eq!(m("https://www.google.com/chrome/").as_deref(), Some("google-chrome"));
        assert_eq!(m("https://www.google.com/intl/en_uk/chrome/?standalone=1").as_deref(), Some("google-chrome"));
        assert_eq!(m("https://www.microsoft.com/en-us/edge/download?form=MA13FJ").as_deref(), Some("microsoft-edge"));
        assert_eq!(m("https://code.visualstudio.com/docs/setup/linux").as_deref(), Some("vscode"));
        assert_eq!(m("https://www.spotify.com/us/download/linux/").as_deref(), Some("spotify"));
        assert_eq!(m("https://docs.docker.com/engine/install/fedora/").as_deref(), Some("docker"));
        assert_eq!(m("HTTPS://Brave.com/linux/").as_deref(), Some("brave"));
        // Not theirs: a look-alike host, a host that only ends the same, another page of a big site, GitHub.
        assert_eq!(m("https://anydesk.com.example.org/linux"), None);
        assert_eq!(m("https://notanydesk.com/"), None);
        assert_eq!(m("https://anydesk.com@example.org/linux"), None);
        assert_eq!(m("https://www.google.com/maps"), None);
        assert_eq!(m("https://open.spotify.com/track/abc"), None);
        assert_eq!(m("https://www.microsoft.com/en-us/windows"), None);
        assert_eq!(m("https://docs.docker.com/desktop/"), None);
        assert_eq!(m("https://github.com/anydesk/x"), None);
        assert_eq!(m("/home/me/Downloads/anydesk.rpm"), None);
    }

    #[test]
    fn resolves_per_system() {
        let v = |id: &str| vendors().into_iter().find(|v| v.id == id).unwrap();
        let fedora = sys("dnf", &["fedora"], "", "x86_64");
        let noble = sys("apt", &["ubuntu", "debian"], "noble", "amd64");
        let mint = sys("apt", &["linuxmint", "ubuntu", "debian"], "noble", "amd64");
        let trixie = sys("apt", &["debian"], "trixie", "amd64");
        let tw = sys("zypper", &["opensuse-tumbleweed", "opensuse", "suse"], "", "x86_64");
        let leap = sys("zypper", &["opensuse-leap", "opensuse", "suse"], "", "x86_64");

        let d = resolve(&v("anydesk"), &fedora).unwrap();
        assert_eq!(d.url, "https://rpm.anydesk.com/fedora/$basearch/");
        assert_eq!(d.file(), "/etc/yum.repos.d/penjing-anydesk.repo");
        assert_eq!(d.key_file(), "/etc/pki/rpm-gpg/penjing-anydesk.asc");
        let d = resolve(&v("tailscale"), &noble).unwrap();
        assert_eq!((d.url.as_str(), d.suite.as_str()), ("https://pkgs.tailscale.com/stable/ubuntu", "noble"));
        assert_eq!(d.key_url, "https://pkgs.tailscale.com/stable/ubuntu/noble.noarmor.gpg");
        assert_eq!(d.file(), "/etc/apt/sources.list.d/penjing-tailscale.sources");
        assert_eq!(resolve(&v("docker"), &mint).unwrap().url, "https://download.docker.com/linux/ubuntu");
        assert_eq!(resolve(&v("docker"), &trixie).unwrap().url, "https://download.docker.com/linux/debian");
        assert!(resolve(&v("tailscale"), &tw).is_ok());
        assert!(resolve(&v("tailscale"), &leap).is_err());
        assert!(resolve(&v("docker"), &tw).unwrap_err().contains("only"));
        assert!(resolve(&v("signal"), &fedora).unwrap_err().contains("apt only"));
        assert!(resolve(&v("anydesk"), &sys("dnf", &["fedora"], "", "aarch64")).unwrap_err().contains("aarch64"));
        assert!(resolve(&v("docker"), &sys("apt", &["ubuntu"], "", "amd64")).unwrap_err().contains("release"));
        assert!(resolve(&v("docker"), &sys("apt", &["ubuntu"], "x;y", "amd64")).is_err());
    }

    #[test]
    fn key_checks() {
        let colons = "pub:-:4096:1:7721F63BD38B4796:1460440275:::-:::scSC::::::23::0:\n\
                      fpr:::::::::EB4C1BFD4F042F6DDDCCEC917721F63BD38B4796:\n\
                      uid:-::::1460440275::A::Google Inc.::::::::::0:\n\
                      sub:e:4096:1:1397BC53640DB551:1460440489:1555048489:::::s::::::23:\n\
                      fpr:::::::::3B068FB4789ABE4AEFA3BB491397BC53640DB551:\n";
        assert_eq!(primary_fprs(colons), vec!["EB4C1BFD4F042F6DDDCCEC917721F63BD38B4796"]);
        let pin = vec!["EB4C1BFD4F042F6DDDCCEC917721F63BD38B4796".to_string()];
        assert!(same_keys(&primary_fprs(colons), &pin));
        // A subkey's fingerprint is not a primary key's.
        assert!(!same_keys(&primary_fprs(colons), &["3B068FB4789ABE4AEFA3BB491397BC53640DB551".to_string()]));
        // One key more than pinned, one key fewer, nothing at all: refused.
        let two = format!("{colons}pub:-:4096:1:X:1::::::::\nfpr:::::::::{}:\n", "A".repeat(40));
        assert!(!same_keys(&primary_fprs(&two), &pin));
        assert!(!same_keys(&[], &pin));
        assert!(!same_keys(&[], &[]));
        // A secret key, or a revoked or expired primary key, in the file: refused even with the right fingerprint.
        let sec = format!("{colons}sec:-:4096:1:X:1::::::::\n");
        assert!(!same_keys(&primary_fprs(&sec), &pin));
        let revoked = colons.replacen("pub:-:", "pub:r:", 1);
        assert!(!same_keys(&primary_fprs(&revoked), &pin));
        let expired = colons.replacen("pub:-:", "pub:e:", 1);
        assert!(!same_keys(&primary_fprs(&expired), &pin));
    }

    #[test]
    fn finds_repository_addresses_and_their_checks() {
        let u = |name: &str, text: &str, zypper: bool| repo_urls(name, text, zypper);
        let repo = "[a]\nbaseurl=https://packages.microsoft.com/yumrepos/vscode\nenabled=1\ngpgcheck=1\n[b]\nenabled=0\nbaseurl=https://x.example/off\n[c]\nbaseurl=https://y.example\ngpgcheck=0\n[d]\nbaseurl=https://z.example\n";
        assert_eq!(
            u("vscode.repo", repo, false),
            vec![
                ("https://packages.microsoft.com/yumrepos/vscode".into(), true),
                ("https://y.example".into(), false),
                ("https://z.example".into(), false)
            ]
        );
        // zypper checks signatures unless told not to.
        assert_eq!(u("z.repo", "[d]\nbaseurl=https://z.example\n", true), vec![("https://z.example".into(), true)]);
        let list = "# deb https://no.example/ x main\ndeb [arch=amd64 signed-by=/k.gpg] https://dl.google.com/linux/chrome/deb/ stable main\ndeb [trusted=yes] https://a.example b c\ndeb [ arch=amd64 allow-insecure=yes ] https://b.example s c\n";
        assert_eq!(
            u("google-chrome.list", list, false),
            vec![
                ("https://dl.google.com/linux/chrome/deb/".into(), true),
                ("https://a.example".into(), false),
                ("https://b.example".into(), false)
            ]
        );
        let sources = "Types: deb\nURIs: https://deb.anydesk.com\nSuites: all\n\nEnabled: no\nURIs: https://off.example\n\nURIs: https://t.example\nTrusted: yes\n";
        assert_eq!(
            u("anydesk.sources", sources, false),
            vec![("https://deb.anydesk.com".into(), true), ("https://t.example".into(), false)]
        );
        assert_eq!(
            norm_url("https://brave-browser-rpm-release.s3.brave.com/$basearch/", "x86_64", "45"),
            norm_url("https://Brave-browser-rpm-release.s3.brave.com/x86_64", "x86_64", "45")
        );
        // Docker's file has both variables, and dnf gives the same repository with both filled in.
        assert_eq!(
            norm_url("https://download.docker.com/linux/fedora/$releasever/$basearch/stable", "x86_64", "45"),
            norm_url("https://download.docker.com/linux/fedora/45/x86_64/stable/", "x86_64", "45")
        );
    }

    #[test]
    fn files_match_by_package_or_homepage() {
        let id = |n: &str, u: &str| vendor_for_package(n, u).map(|v| v.id);
        assert_eq!(id("anydesk", "").as_deref(), Some("anydesk"));
        assert_eq!(id("google-chrome-stable", "").as_deref(), Some("google-chrome"));
        assert_eq!(id("something", "http://www.anydesk.com").as_deref(), Some("anydesk"));
        assert_eq!(id("something", "https://example.org"), None);
        assert_eq!(id("", "https://anydesk.com"), None);
        // Only absolute paths reach rpm or dpkg-deb; other files are not read.
        assert!(file_package(Path::new("-q.rpm")).is_none());
        assert!(file_package(Path::new("/nonexistent/x.AppImage")).is_none());
    }

    #[test]
    fn os_release_values() {
        let r = os_release("ID=\"opensuse-tumbleweed\"\nID_LIKE=\"opensuse suse\"\nVERSION_CODENAME=noble\n");
        assert_eq!(r["ID"], "opensuse-tumbleweed");
        assert_eq!(r["ID_LIKE"], "opensuse suse");
        assert_eq!(r["VERSION_CODENAME"], "noble");
    }
}
