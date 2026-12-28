//! GitHub: its API, an app's newest release, and finding the repository an app comes from.

use super::assets::pick_asset;
use super::exec::{GUARD, cmd, run_text};
use super::manifest::Manifest;
use super::sources::{Hash, Release};
use super::version::key;
use serde_json::{Value, json};
use std::process::Stdio;

pub(super) fn newest_github(m: &Manifest) -> Result<Release, String> {
    let repo = m.source.github.as_deref().ok_or("no source.github")?;
    let suffix = m.source.asset.as_deref().ok_or("no source.asset")?;
    let url = format!("https://api.github.com/repos/{repo}/releases?per_page=50");
    let body = gh_api(&url).ok_or_else(|| gh_failed(&url))?;
    let releases: Vec<Value> = serde_json::from_str(&body).map_err(|e| format!("{url}: {e}"))?;
    let mut best: Option<Release> = None;
    for r in &releases {
        let tag = r["tag_name"].as_str().unwrap_or("");
        if r["draft"] == json!(true) || key(tag).is_none() {
            continue;
        }
        if tag.trim_start_matches('v').contains('-')
            && !m.source.pre.as_ref().is_some_and(|p| tag.contains(&format!("-{p}.")))
        {
            continue;
        }
        // "{version}" in the asset: the whole name must match ("windscribe_{version}_amd64_fedora.rpm" is not
        // "windscribe-cli_..."). Without it: the end of the name, as older manifests have it.
        let exact = suffix.replace("{version}", tag.trim_start_matches('v'));
        let fits = |n: &str| if suffix.contains("{version}") { n == exact } else { n.ends_with(suffix) };
        let Some(a) = r["assets"].as_array().into_iter().flatten().find(|a| a["name"].as_str().is_some_and(fits))
        else {
            continue;
        };
        if best.as_ref().is_none_or(|b| key(tag) > key(&b.tag)) {
            best = Some(Release {
                tag: tag.to_string(),
                url: a["browser_download_url"].as_str().unwrap_or("").to_string(),
                hash: match a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")) {
                    Some(h) => Hash::Sha256Hex(h.to_string()),
                    None => Hash::None,
                },
            });
        }
    }
    best.ok_or_else(|| format!("{repo}: no release has an asset ending in {suffix}"))
}

/// GitHub's API. With a token (GITHUB_TOKEN, GH_TOKEN, or the `gh` login) the limits are 5,000 calls
/// and 30 searches an hour/minute instead of 60 and 10. Only GET requests. The token goes to curl on
/// stdin, so it never shows in the process list.
pub(super) fn gh_api(url: &str) -> Option<String> {
    use std::io::Write;
    static TOKEN: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    // A link an agent chose (GUARD) is read without the user's token: a private repository's files must not reach
    // the agent.
    let token = if GUARD.get().is_some() {
        &None
    } else {
        TOKEN.get_or_init(|| {
            std::env::var("GITHUB_TOKEN")
                .or_else(|_| std::env::var("GH_TOKEN"))
                .ok()
                .or_else(|| run_text("gh", &["auth", "token"]).map(|s| s.trim().to_string()))
                .filter(|s| !s.is_empty() && !s.contains(char::is_whitespace))
        })
    };
    let mut cmd = cmd("curl");
    cmd.args(["-fsS", "-m", "30", "-H", "Accept: application/vnd.github+json", "-H", "@-", "--", url]);
    let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().ok()?;
    if let Some(mut w) = child.stdin.take() {
        let _ = match token {
            Some(t) => writeln!(w, "Authorization: Bearer {t}"),
            None => Ok(()),
        };
    }
    let o = child.wait_with_output().ok()?;
    if !o.status.success() {
        // curl -f says "The requested URL returned error: 403" (or 429) when GitHub's hourly limit is used up.
        let e = String::from_utf8_lossy(&o.stderr);
        if e.contains("error: 403") || e.contains("error: 429") {
            GH_LIMITED.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

static GH_LIMITED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Why a GitHub call failed, in words a person can act on.
pub(super) fn gh_failed(url: &str) -> String {
    if GH_LIMITED.load(std::sync::atomic::Ordering::Relaxed) {
        "GitHub refused for now: without a login it allows 60 checks an hour from one internet address. Try again \
         later, or log in once with the GitHub CLI (gh auth login) to raise the limit"
            .to_string()
    } else {
        format!("could not read {url}")
    }
}

/// Where `find_source` found an app, and how sure it is.
pub struct Found {
    pub repo: String,
    /// "same file": a release holds the very file you have: same SHA-256 (GitHub's asset digest).
    /// "same version": a release holds a file with the same name and version, but its checksum is not
    /// known to match yours (anyone can upload a file with that name). Check the repo before Add.
    /// "same name": the repo or its owner has the app's name and a Linux download. Check it before Add.
    pub confidence: &'static str,
    pub asset: String,
}

fn norm(s: &str) -> String {
    s.to_lowercase().chars().filter(char::is_ascii_alphanumeric).collect()
}

/// Search GitHub for an app by name: the best repo that publishes its Linux file.
/// `version` (from the installed package or the file name) makes a "same version" match possible, and
/// `sha256` (of the user's own file) a "same file" match: only that one is trusted without a look.
pub fn find_source(name: &str, version: Option<&str>, ext: Option<&str>, sha256: Option<&str>) -> Option<Found> {
    let q = format!("https://api.github.com/search/repositories?q={}+in:name&per_page=6", name.replace(' ', "+"));
    let found = search_repos(&q, name, version, ext, sha256);
    if found.as_ref().is_some_and(|f| f.confidence != "same name") {
        return found;
    }
    // The name may be the owner's, not the repo's (supabase/cli): look through that owner's repos.
    let q =
        format!("https://api.github.com/search/repositories?q=user:{}&sort=stars&per_page=20", name.replace(' ', "+"));
    search_repos(&q, name, version, ext, sha256).or(found)
}

fn search_repos(q: &str, name: &str, version: Option<&str>, ext: Option<&str>, sha256: Option<&str>) -> Option<Found> {
    let hits: Value = serde_json::from_str(&gh_api(q)?).ok()?;
    let lname = name.to_lowercase();
    let mut by_name: Option<Found> = None;
    let mut by_version: Option<Found> = None;
    for item in hits["items"].as_array()?.iter() {
        if by_name.is_some() && version.is_none() {
            break; // nothing better can come: a "same file" match needs a version
        }
        let (Some(full), Some(rname), Some(owner)) =
            (item["full_name"].as_str(), item["name"].as_str(), item["owner"]["login"].as_str())
        else {
            continue;
        };
        let same_name = norm(rname) == norm(name) || norm(owner) == norm(name);
        if version.is_none() && !same_name {
            continue; // nothing else could make it a match: save the API call
        }
        let Some(b) = gh_api(&format!("https://api.github.com/repos/{full}/releases?per_page=5")) else { continue };
        let rels: Vec<Value> = serde_json::from_str(&b).unwrap_or_default();
        let assets: Vec<Value> =
            rels.iter().flat_map(|r| r["assets"].as_array().cloned().unwrap_or_default()).collect();
        let fits_ext = |n: &str| ext.is_none_or(|e| n.to_lowercase().ends_with(e));
        if let Some(v) = version {
            for a in &assets {
                let Some(n) = a["name"].as_str() else { continue };
                if !(fits_ext(n) && n.contains(v) && starts_with_name(&n.to_lowercase(), &lname)) {
                    continue;
                }
                // Same name and version is not proof: only the checksum of the user's own file is.
                if let Some(want) = sha256
                    && a["digest"].as_str().is_some_and(|d| d.eq_ignore_ascii_case(&format!("sha256:{want}")))
                {
                    return Some(Found { repo: full.to_string(), confidence: "same file", asset: n.to_string() });
                }
                if by_version.is_none() {
                    by_version =
                        Some(Found { repo: full.to_string(), confidence: "same version", asset: n.to_string() });
                }
            }
        }
        if same_name && by_name.is_none() {
            let has_assets =
                |r: &&Value| r["draft"] != json!(true) && r["assets"].as_array().is_some_and(|a| !a.is_empty());
            let newest: Vec<String> = rels
                .iter()
                .find(|r| has_assets(r) && r["prerelease"] != json!(true))
                .or_else(|| rels.iter().find(has_assets))
                .map(|r| {
                    r["assets"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|a| a["name"].as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            // Matched by owner only: the file must carry the app's name (supabase_linux_amd64.tar.gz).
            let by_owner = norm(rname) != norm(name);
            let filtered: Vec<String> =
                newest.into_iter().filter(|n| fits_ext(n) && (!by_owner || norm(n).starts_with(&norm(name)))).collect();
            if let Some((a, _)) = pick_asset(&filtered, None, None) {
                by_name = Some(Found { repo: full.to_string(), confidence: "same name", asset: a });
            }
        }
    }
    by_version.or(by_name)
}

/// "windscribe_2.25.8_amd64.rpm" starts with the name "windscribe"; "windscribe-cli_2.25.8" does not.
pub(super) fn starts_with_name(file: &str, name: &str) -> bool {
    let f = file.as_bytes();
    file.starts_with(name)
        && f.len() > name.len() + 1
        && matches!(f[name.len()], b'-' | b'_')
        && f[name.len() + 1].is_ascii_digit()
}

/// "owner/name" of a GitHub link.
pub(crate) fn github_repo(link: &str) -> Option<String> {
    let rest = link.trim_end_matches('/').split("github.com/").nth(1)?;
    let mut p = rest.split('/');
    let (o, r) = (p.next()?, p.next()?);
    (!o.is_empty() && !r.is_empty()).then(|| format!("{o}/{}", r.trim_end_matches(".git")))
}

/// A project's README, as text.
pub(crate) fn readme(repo: &str) -> Option<String> {
    use base64::Engine;
    let v: Value = serde_json::from_str(&gh_api(&format!("https://api.github.com/repos/{repo}/readme"))?).ok()?;
    let packed: String = v["content"].as_str()?.split_whitespace().collect();
    let bytes = base64::engine::general_purpose::STANDARD.decode(packed).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// The project GitHub leads this name to: its own, or the new one after it moved.
pub(crate) fn renamed_to(repo: &str) -> Option<String> {
    let (url, _) = super::sources::follow(&format!("https://github.com/{repo}")).ok()?;
    github_repo(&url)
}
