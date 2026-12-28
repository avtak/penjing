//! `penjing add`: from a link or a file to a manifest the user looks at and saves.

use super::archive::{LOCAL_ARCHIVE, inspect_archive};
use super::assets::{archive_ext, is_download, kind_of, pattern, pick_asset, pretty_name, stable_suffix};
use super::exec::{run_text, wrong_package};
use super::github::{find_source, gh_api, gh_failed, github_repo};
use super::install::install_file;
use super::manifest::{Manifest, apps_dir, manifest_path, names_ok};
use super::presence::on_disk;
use super::sources::{follow, page_links};
use super::version::{find_version, version_in_url};
use serde_json::{Value, json};
use std::path::Path;

/// What `add` found: the manifest to show and save, and what the user should know.
pub struct Draft {
    pub toml: String,
    pub id: String,
    pub notes: Vec<String>,
    /// The app is on this machine already.
    pub installed: bool,
    /// A downloaded file to install on Save (not installed yet).
    pub file: Option<String>,
}

/// `penjing add <link or file>`: work out where new versions come from and draft a manifest.
/// Nothing is written; `save` does that after the user has looked.
pub fn add(link: &str) -> Result<Draft, String> {
    let link = link.trim();
    let path = Path::new(link.strip_prefix("file://").unwrap_or(link));
    if !link.contains("://") || link.starts_with("file://") {
        let d = add_file(path)?;
        written_ok(&d.toml)?;
        return Ok(d);
    }
    let mut notes = vec![];
    let toml = add_link(link, &mut notes)?;
    written_ok(&toml)?;
    if toml.contains("FILL IN") {
        notes.push("This is an archive (.tar.gz): fill in the two FILL IN lines, the folder inside it and the program to start. Or ask an agent once.".into());
    }
    Ok(draft(toml, notes, None))
}

/// A manifest drafted from a link holds text from web pages and feeds (file names, versions). None of it may need
/// escaping: no backslash, no control character but the line ends, and the whole must read as a manifest. So a
/// name with a quote or a line break cannot write a line of its own.
fn written_ok(toml: &str) -> Result<(), String> {
    if toml.contains('\\') || toml.chars().any(|c| c.is_control() && c != '\n') {
        return Err("The page or feed names its file with characters Penjing does not write into a manifest.".into());
    }
    Manifest::read(toml).and_then(|m| names_ok(&m)).map_err(|e| {
        format!(
            "The draft does not read as a manifest ({e}). The page or feed names its file in a way Penjing cannot use."
        )
    })
}

fn draft(toml: String, mut notes: Vec<String>, file: Option<String>) -> Draft {
    let id = toml
        .lines()
        .find_map(|l| l.strip_prefix("id = \""))
        .and_then(|r| r.split('"').next())
        .unwrap_or("app")
        .to_string();
    // Not `installed`, which runs `<name> --version`: a draft only looks, and its name came from a web page, so that
    // would start any program of that name, also for an agent's suggestion (review 20.12.2026).
    let installed = Manifest::read(&toml).ok().is_some_and(|m| {
        let command = m.install.version_cmd.as_deref().and_then(|c| c.split_whitespace().next());
        m.install.kind == "updater" || on_disk(&m) || command.is_some_and(crate::plugin::on_path)
    });
    if manifest_path(&id).exists() {
        notes.push(format!(
            "An app with the id \"{id}\" is listed already. Change the id, or remove {} first.",
            manifest_path(&id).display()
        ));
    }
    Draft { toml, id, notes, installed, file: if installed { None } else { file } }
}

/// A link: GitHub, an update feed, a "latest" link that redirects, a direct file, or a download page.
fn add_link(link: &str, notes: &mut Vec<String>) -> Result<String, String> {
    if let Some(repo) = github_repo(link) {
        return add_github(&repo, None);
    }
    if link.ends_with(".yml") || link.ends_with(".yaml") {
        return add_electron(link);
    }
    let (fin, _) = follow(link)?;
    if is_download(&fin) {
        if let Some(repo) = github_repo(&fin) {
            return add_github(&repo, None);
        }
        if let Some(why) = wrong_package(kind_of(fin.split(['?', '#']).next().unwrap_or(&fin))) {
            return Err(format!("{fin}: {why}. Look for the app's AppImage, or its package for this system."));
        }
        let ver = version_in_url(&fin)
            .ok_or_else(|| format!("{fin} has no version number in it, so Penjing cannot tell old from new."))?;
        if fin != link && version_in_url(link).is_none() {
            notes.push(format!(
                "This is a \"latest\" link: it leads to {fin} today. penjing follows it on every check."
            ));
            return Ok(add_redirect(link, &fin, &ver));
        }
        // One version's file. Its folder may list the others.
        let dir = fin.rsplit_once('/').map_or(fin.as_str(), |x| x.0).to_string();
        let name = fin.rsplit('/').next().unwrap_or(&fin);
        let pat = pattern(name, &ver);
        if let Some(html) = run_text("curl", &["-fsSL", "-m", "30", "-A", "Mozilla/5.0", "--", &format!("{dir}/")])
            && !page_links(&html, &pat, &format!("{dir}/")).is_empty()
        {
            return Ok(add_page_source(&format!("{dir}/"), name, &pat, &ver));
        }
        return Err(format!(
            "This link is for version {ver} only, and its folder lists no other versions. Give the page where you clicked Download, or the link behind the button before it changes to a version."
        ));
    }
    let html = run_text("curl", &["-fsSL", "-m", "30", "-A", "Mozilla/5.0", "--", link])
        .ok_or_else(|| format!("could not read {link}"))?;
    let found = page_urls(&html);
    // A page may link to several GitHub projects (a footer library, say): the first with a Linux release wins.
    let mut repos: Vec<String> = found.iter().filter_map(|u| github_repo(u)).collect();
    repos.dedup();
    for repo in repos.iter().take(5) {
        if let Ok(t) = add_github(repo, None) {
            notes.push(format!("The page points to GitHub ({repo}); Penjing uses its releases, which give a SHA-256."));
            return Ok(t);
        }
    }
    if let Some(feed) = found.iter().find(|u| u.ends_with("latest-linux.yml")) {
        return add_electron(feed);
    }
    let files: Vec<String> =
        found.iter().filter(|u| is_download(u)).map(|u| u.rsplit('/').next().unwrap_or(u).to_string()).collect();
    if let Some((name, _)) = pick_asset(&files, None, None)
        && let Some(ver) = version_in_url(&name)
    {
        let pat = pattern(&name, &ver);
        notes.push(format!(
            "The page lists {name}. Penjing reads the page on every check and takes the highest version matching {pat}."
        ));
        return Ok(add_page_source(link, &name, &pat, &ver));
    }
    Err(format!(
        "No download link on {link}. The page probably builds its links with JavaScript. Try the link behind its Download button (right-click, Copy link), or the downloaded file."
    ))
}

fn add_redirect(link: &str, fin: &str, ver: &str) -> String {
    let file = fin.split(['?', '#']).next().unwrap_or(fin).rsplit('/').next().unwrap_or(fin).to_string();
    let host = link.split("//").nth(1).and_then(|h| h.split('/').next()).unwrap_or("app");
    let (id, name) = pretty_name(&file).unwrap_or_else(|| {
        let b = file.split('.').next().unwrap_or(host).to_lowercase();
        let n = b.get(..1).map_or(String::new(), |c| c.to_uppercase() + &b[1..]);
        (b, n)
    });
    let mut t = format!("# Written by `penjing add` from {link} ({ver}, {file}). Check it before you rely on it.\n");
    t.push_str("# The site publishes no hash: Penjing checks only the size it reports.\n");
    t.push_str(&head(&id, &name, &[]));
    t.push_str(&format!("\n[source]\nformat = \"redirect\"\nfeed = \"{link}\"\n"));
    t.push_str(&install_block(&id, &name, kind_of(&file), &file, None));
    t
}

fn add_page_source(page: &str, file: &str, pat: &str, ver: &str) -> String {
    let (id, name) = pretty_name(file).unwrap_or_else(|| ("app".into(), "App".into()));
    let mut t = format!("# Written by `penjing add` from {page} ({ver}, {file}). Check it before you rely on it.\n");
    t.push_str("# The site publishes no hash: Penjing checks only the size it reports.\n");
    t.push_str(&head(&id, &name, &[]));
    t.push_str(&format!("\n[source]\nformat = \"page\"\nfeed = \"{page}\"\nfile = \"{pat}\"\n"));
    t.push_str(&install_block(&id, &name, kind_of(file), file, None));
    t
}

fn head(id: &str, name: &str, process: &[String]) -> String {
    let p = if process.is_empty() { vec![id.to_string()] } else { process.to_vec() };
    let list = p.iter().map(|x| format!("\"{x}\"")).collect::<Vec<_>>().join(", ");
    format!(
        "id = \"{id}\"\nname = \"{name}\"\nprocess = [{list}]   # the process name while it runs: check with pgrep -a\n"
    )
}

/// The program an installed RPM starts from its menu entry: /opt/windscribe/Windscribe -> "Windscribe".
fn rpm_process(pkg: &str) -> Vec<String> {
    // The package's files from rpm, or from dpkg for a .deb.
    let files = run_text("rpm", &["-ql", pkg]).or_else(|| run_text("dpkg", &["-L", pkg])).unwrap_or_default();
    let mut out = vec![];
    for f in files.lines().filter(|f| f.starts_with("/usr/share/applications/") && f.ends_with(".desktop")) {
        let txt = std::fs::read_to_string(f).unwrap_or_default();
        if let Some(exec) = txt.lines().find_map(|l| l.strip_prefix("Exec=")) {
            let prog = exec.split_whitespace().next().unwrap_or("").rsplit('/').next().unwrap_or("");
            if !prog.is_empty() && prog != "env" && !out.contains(&prog.to_string()) {
                out.push(prog.chars().take(15).collect()); // pgrep -x sees at most 15 characters
            }
        }
    }
    out
}

/// A downloaded .rpm or .AppImage: read its name and version, then look for the same file on GitHub
/// (a release asset with the same name and version), then on the vendor's page.
fn add_file(path: &Path) -> Result<Draft, String> {
    let p = path.to_string_lossy().to_string();
    if !path.is_file() {
        return Err(format!("{p}: no such file. Paste a link (https://...) or choose a file."));
    }
    let file = path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
    let mut notes = vec![];
    let (pkg, ver, url, ext) = match kind_of(&file) {
        "rpm" => {
            let q = run_text("rpm", &["-qp", "--nosignature", "--qf", "%{NAME}\n%{VERSION}\n%{URL}\n", &p])
                .ok_or_else(|| format!("{file} is not a readable RPM"))?;
            let mut l = q.lines().map(String::from);
            (l.next().unwrap_or_default(), l.next().unwrap_or_default(), l.next().unwrap_or_default(), ".rpm")
        }
        "deb" => {
            if let Some(why) = wrong_package("deb") {
                return Err(format!("{file}: {why}. Look for the app's AppImage, or its package for this system."));
            }
            let field =
                |f: &str| run_text("dpkg-deb", &["-f", &p, f]).map(|v| v.trim().to_string()).unwrap_or_default();
            let (pkg, raw) = (field("Package"), field("Version"));
            if pkg.is_empty() {
                return Err(format!("{file} is not a readable .deb"));
            }
            let v = raw.split_once(':').map_or(raw.as_str(), |x| x.1);
            let ver = v.rsplit_once('-').map_or(v, |x| x.0).to_string();
            (pkg, ver, field("Homepage"), ".deb")
        }
        "appimage" => {
            let ver = version_in_url(&file)
                .ok_or_else(|| format!("{file} has no version in its name, so Penjing cannot tell old from new"))?;
            let (id, _) = pretty_name(&file).ok_or_else(|| format!("cannot read an app name from {file}"))?;
            (id, ver, String::new(), ".appimage")
        }
        // An archive says nothing about where it came from: only GitHub's checksum of the very same file can
        // (below). Its name gives the app and the version to look for.
        _ if archive_ext(&file).is_some() => {
            let ext = archive_ext(&file).unwrap_or(".tar.gz");
            let ver = version_in_url(&file).ok_or_else(|| format!("{file} has no version in its name, so Penjing cannot tell old from new. Paste the download link instead."))?;
            let (id, _) = pretty_name(&file)
                .ok_or_else(|| format!("cannot read an app name from {file}. Paste the download link instead."))?;
            (id, ver, String::new(), ext)
        }
        _ => {
            return Err(format!(
                "{file}: Penjing adds .rpm, .deb, .AppImage and .tar.gz files. For anything else, paste the download link instead."
            ));
        }
    };
    notes.push(format!("The file is {pkg} {ver}."));
    let sha = run_text("sha256sum", &[&p]).and_then(|o| o.split_whitespace().next().map(String::from));
    let found =
        if github_repo(&url).is_some() { None } else { find_source(&pkg, Some(&ver), Some(ext), sha.as_deref()) };
    if let Some(f) = found.as_ref().filter(|f| f.confidence == "same version") {
        notes.push(format!(
            "GitHub {} has a file named like yours ({}), but its checksum is not known to match your file, so Penjing does not use it by itself. If it is the vendor's own repo, add it by its link: https://github.com/{}",
            f.repo, f.asset, f.repo
        ));
    }
    let same = found.filter(|f| f.confidence == "same file");
    if archive_ext(&file).is_some() {
        let Some(f) = &same else {
            let tail = notes.iter().skip(1).cloned().collect::<Vec<_>>().join(" ");
            return Err(format!("No GitHub release has this very file (same SHA-256), so Penjing cannot tell where its updates come from. Paste the download page's link instead. {tail}").trim_end().to_string());
        };
        // The release's copy is the user's file: look inside the file at hand instead of downloading it again.
        if let Ok(mut l) = LOCAL_ARCHIVE.lock() {
            *l = Some((f.asset.clone(), path.to_path_buf()));
        }
    }
    let repo = github_repo(&url).or_else(|| same.map(|f| f.repo));
    let toml = if let Some(repo) = repo {
        notes.push(format!("GitHub {repo} publishes this very file (same SHA-256): updates come from there."));
        add_github(&repo, Some((&pkg, ext)))?
    } else if let Some(t) = (!url.is_empty()).then(|| vendor_page(&url, &file, &ver)).flatten() {
        notes.push(format!("{url} lists this file: Penjing reads that page on every check."));
        t
    } else {
        notes.push(format!(
            "No update source found: not on GitHub, and {} lists no download. penjing lists the app but cannot check it. Paste the download link later to change that.",
            if url.is_empty() { "the file names no website".into() } else { url.clone() }
        ));
        manual(&pkg, &file, &ver)
    };
    Ok(draft(toml, notes, Some(p)))
}

fn vendor_page(url: &str, file: &str, ver: &str) -> Option<String> {
    let html = run_text("curl", &["-fsSL", "-m", "30", "-A", "Mozilla/5.0", "--", url])?;
    let pat = pattern(file, ver);
    (!page_links(&html, &pat, url).is_empty()).then(|| add_page_source(url, file, &pat, ver))
}

fn manual(pkg: &str, file: &str, ver: &str) -> String {
    let name = pretty_name(file).map_or_else(|| pkg.to_string(), |x| x.1);
    let mut t =
        format!("# Written by `penjing add` from {file} ({ver}). No update source known: listed, never checked.\n");
    t.push_str(&head(pkg, &name, &rpm_process(pkg)));
    t.push_str("\n[source]\nformat = \"manual\"\n");
    t.push_str(&install_block(pkg, &name, kind_of(file), file, Some(pkg)));
    t
}

/// Check a manifest the user may have edited, write it, and install the downloaded file if given.
pub fn save(toml: &str, file: Option<&str>) -> Result<String, String> {
    let m = Manifest::read(toml).map_err(|e| format!("The manifest has a mistake: {e}"))?;
    if toml.contains("FILL IN") {
        return Err("Fill in the lines marked FILL IN first.".into());
    }
    if m.id.is_empty() || m.id.contains(['/', '.', ' ']) {
        return Err(format!("id \"{}\" must be one word without / or dots", m.id));
    }
    names_ok(&m)?;
    let path = manifest_path(&m.id);
    if path.exists() {
        return Err(format!("{} exists already. Nothing written.", path.display()));
    }
    if let Some(f) = file {
        install_file(&m, Path::new(f))?;
    }
    std::fs::create_dir_all(apps_dir()).map_err(|e| e.to_string())?;
    std::fs::write(&path, toml).map_err(|e| e.to_string())?;
    Ok(format!("{} is added. Penjing checks it from now on.", m.name))
}

fn add_github(repo: &str, want: Option<(&str, &str)>) -> Result<String, String> {
    let url = format!("https://api.github.com/repos/{repo}/releases?per_page=20");
    let body = gh_api(&url).ok_or_else(|| gh_failed(&url))?;
    let releases: Vec<Value> = serde_json::from_str(&body).map_err(|e| format!("{url}: {e}"))?;
    let stable = releases.iter().find(|r| r["draft"] != json!(true) && r["prerelease"] != json!(true));
    let (rel, pre) = match stable {
        Some(r) => (r, None),
        None => {
            let r = releases.first().ok_or_else(|| {
                format!("{repo} has no releases. If it is built from source, it needs an updater script.")
            })?;
            let tag = r["tag_name"].as_str().unwrap_or("");
            let ch = tag.split_once('-').and_then(|(_, p)| p.split('.').next()).map(String::from);
            (r, ch)
        }
    };
    let tag = rel["tag_name"].as_str().unwrap_or("");
    let names: Vec<String> =
        rel["assets"].as_array().into_iter().flatten().filter_map(|a| a["name"].as_str().map(String::from)).collect();
    let (asset, kind) =
        pick_asset(&names, want.map(|w| w.0), want.map(|w| w.1)).ok_or_else(|| nothing_for_here(repo, tag, &names))?;
    let has_digest =
        rel["assets"].as_array().into_iter().flatten().any(|a| a["name"] == json!(asset) && a["digest"].is_string());
    let repo_name = repo.rsplit('/').next().unwrap_or(repo);
    // The app's own name from its file ("windscribe_2.25.8..." -> Windscribe), not the repo's ("Desktop-App").
    let (id, name) = match (want, pretty_name(&asset)) {
        (Some((pkg, _)), Some((_, n))) => (pkg.to_lowercase(), n),
        (None, Some(x)) => x,
        _ => (repo_name.to_lowercase(), repo_name.to_string()),
    };
    let rpm_name = want.map(|w| w.0.to_string());
    let v = tag.trim_start_matches('v');
    // An archive: look inside it for the folder and the program, so the draft needs no FILL IN.
    let inside = if kind == "tar" {
        let a = rel["assets"].as_array().into_iter().flatten().find(|a| a["name"] == json!(asset));
        let url = a.and_then(|a| a["browser_download_url"].as_str()).unwrap_or("");
        let size = a.and_then(|a| a["size"].as_u64()).unwrap_or(0);
        Some(inspect_archive(url, size, &id, v))
    } else {
        None
    };
    let process = match &inside {
        Some(Ok((_, exec))) => vec![exec.rsplit('/').next().unwrap_or(exec).to_string()],
        _ if kind == "rpm" || kind == "deb" => rpm_process(rpm_name.as_deref().unwrap_or(&id)),
        _ => vec![],
    };
    let mut t = format!(
        "# Written by `penjing add` from https://github.com/{repo} ({tag}, {asset}). Check it before you rely on it.\n"
    );
    if !has_digest {
        t.push_str("# WARNING: GitHub gives no SHA-256 for this file, so Penjing will refuse to install it.\n");
    }
    t.push_str(&head(&id, &name, &process));
    let asset_pat = if asset.contains(v) { pattern(&asset, v) } else { asset.clone() };
    t.push_str(&format!("\n[source]\ngithub = \"{repo}\"\nasset = \"{asset_pat}\"\n"));
    if let Some(p) = pre {
        t.push_str(&format!("pre = \"{p}\"\n"));
    }
    t.push_str(&install_block(&id, &name, kind, &asset, rpm_name.as_deref()));
    match inside {
        Some(Ok((from, exec))) => {
            let link = exec.rsplit('/').next().unwrap_or(&exec).to_string();
            t = t
                .replace(FILL_FROM, &format!("from = \"{from}\""))
                .replace(FILL_EXEC, &format!("exec = \"{exec}\"\nlink = \"{link}\"   # a command in ~/.local/bin"));
        }
        Some(Err(why)) => t.push_str(&format!("# {why}\n")),
        None => {}
    }
    Ok(t)
}

/// Why no file of a release is taken. A .flatpak file is one for this computer, but alone it brings no updates.
fn nothing_for_here(repo: &str, tag: &str, names: &[String]) -> String {
    if let Some(f) = names.iter().find(|n| n.ends_with(".flatpak")) {
        return format!(
            "{repo} {tag} has only a Flatpak file ({f}), which would get no updates. If the app is on Flathub, paste the link of its page there."
        );
    }
    format!("{repo} {tag}: no Linux file for this computer ({}) among {names:?}", std::env::consts::ARCH)
}

const FILL_FROM: &str = "from = \"FILL IN: the folder inside the archive\"";

const FILL_EXEC: &str = "exec = \"FILL IN: the program inside it\"";

fn add_electron(feed: &str) -> Result<String, String> {
    let host = feed.split("//").nth(1).and_then(|h| h.split('/').next()).unwrap_or("app");
    let body = run_text("curl", &["-fsSL", "-m", "30", "--", feed]).ok_or_else(|| format!("could not read {feed}"))?;
    let version = body
        .lines()
        .find_map(|l| l.strip_prefix("version:"))
        .map(|v| v.trim().to_string())
        .ok_or("not an electron-updater feed: no version line")?;
    let names: Vec<String> = body
        .lines()
        .filter_map(|l| l.trim().strip_prefix("- url:"))
        .map(|u| u.trim().rsplit('/').next().unwrap_or("").to_string())
        .collect();
    let (file, kind) = pick_asset(&names, None, None).ok_or_else(|| {
        format!("{feed}: no Linux file for this computer ({}) among {names:?}", std::env::consts::ARCH)
    })?;
    let (id, name) = pretty_name(&file).unwrap_or_else(|| {
        let h = host.split('.').rev().nth(1).unwrap_or(host).to_lowercase();
        (h.clone(), h)
    });
    let mut t =
        format!("# Written by `penjing add` from {feed} ({version}, {file}). Check it before you rely on it.\n");
    t.push_str(&head(&id, &name, &[]));
    t.push_str(&format!(
        "\n[source]\nfeed = \"{feed}\"\nformat = \"electron\"\nfile = \"{}\"\n",
        stable_suffix(&file, &version)
    ));
    t.push_str(&install_block(&id, &name, kind, &file, None));
    Ok(t)
}

fn install_block(id: &str, name: &str, kind: &str, file: &str, rpm: Option<&str>) -> String {
    match kind {
        "appimage" => format!(
            "\n[install]\nkind = \"appimage\"\npath = \"~/Applications/{name}.AppImage\"\nversion_file = \"~/Applications/{name}.version\"\nlink = \"{id}\"\n"
        ),
        "binary" => format!(
            "\n[install]\nkind = \"binary\"\npath = \"~/.local/bin/{id}\"\nversion_cmd = \"{id} --version\"   # check: the last word must be the version\n"
        ),
        "rpm" => {
            let guess = find_version(file)
                .map(|(a, _)| file[..a].trim_end_matches(['-', '_', 'v']))
                .filter(|s| !s.is_empty())
                .unwrap_or(id);
            let pkg = rpm.unwrap_or(guess);
            format!("\n[install]\nkind = \"rpm\"\nrpm = \"{pkg}\"\n")
        }
        "deb" => {
            let guess = file.split('_').next().filter(|s| !s.is_empty()).unwrap_or(id);
            format!("\n[install]\nkind = \"deb\"\ndeb = \"{}\"\n", rpm.unwrap_or(guess))
        }
        // Not ~/.local/share/{id}: many programs keep their own data there (zoxide, atuin, Zed), and an update
        // moves the whole folder aside (review 20.12.2026).
        _ => format!(
            "\n[install]\nkind = \"tar\"\npath = \"~/.local/opt/{id}\"\nversion_file = \"~/.local/opt/{id}.version\"\n{FILL_FROM}\n{FILL_EXEC}\n"
        ),
    }
}

/// Every URL in a page's HTML, in order, once.
fn page_urls(html: &str) -> Vec<String> {
    let mut found: Vec<String> = vec![];
    for part in html.split(['"', '\'']) {
        if part.starts_with("http") && !part.contains(' ') && !found.iter().any(|f| f == part) {
            found.push(part.to_string());
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::super::testing::Tmp;
    use super::*;

    /// A draft looks for the app; it starts no program (the name came from a web page).
    #[test]
    fn a_draft_runs_nothing() {
        use std::os::unix::fs::PermissionsExt;
        let t = Tmp::new("draft");
        let prog = t.file("prog", &format!("#!/bin/sh\ntouch {}/ran\necho 1.0\n", t.0.display()));
        std::fs::set_permissions(&prog, std::fs::Permissions::from_mode(0o755)).unwrap();
        let toml = format!(
            "id = \"penjing-test-none\"\nname = \"P\"\n[source]\ngithub = \"o/p\"\n[install]\nkind = \"binary\"\npath = \"{p}\"\nversion_cmd = \"{p} --version\"\n",
            p = prog.display()
        );
        assert!(draft(toml, vec![], None).installed);
        assert!(!t.0.join("ran").exists(), "the draft started the program");
    }

    #[test]
    fn a_draft_needs_no_escaping() {
        let ok = "id = \"a\"\nname = \"A\"\n[source]\ngithub = \"o/a\"\n[install]\nkind = \"appimage\"\n";
        assert!(written_ok(ok).is_ok());
        assert!(written_ok(&ok.replace("name = \"A\"", "name = \"A\\\"\"")).is_err(), "a backslash");
        assert!(written_ok(&format!("# from x\r{ok}")).is_err(), "a control character");
        assert!(written_ok("id = \"a\"\nname = \"A\" updater = \"sh\"\n").is_err(), "two keys on a line");
    }
}
