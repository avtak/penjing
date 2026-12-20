//! Where new versions come from: one function per kind of source, each giving a `Release`.

use super::apt_repo::newest_apt;
use super::assets::wrong_arch;
use super::exec::run_text;
use super::github::newest_github;
use super::manifest::Manifest;
use super::version::{key, version_in_url};
use serde_json::Value;

pub(super) struct Release {
    pub(super) tag: String,
    pub(super) url: String,
    pub(super) hash: Hash,
}

/// What the source publishes about the file. No hash, no install.
pub(super) enum Hash {
    Sha256Hex(String),
    Sha512B64(String),
    /// The vendor publishes no hash, only the size. Weaker; the user is told.
    Size(u64),
    None,
}

/// An address from a feed, a page or a template, before it goes to curl: https, and nothing curl could read as an
/// option or as more than one address.
pub(super) fn plain_url(url: &str) -> Result<(), String> {
    if url.starts_with("https://") && !url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Ok(());
    }
    Err(format!(
        "the source gave no https:// address to download from: {:?}",
        url.chars().take(200).collect::<String>()
    ))
}

/// The newest release that has the asset; stable always counts, prereleases only for `pre`.
pub(super) fn newest(m: &Manifest) -> Result<Release, String> {
    let r = newest_of(m)?;
    plain_url(&r.url)?;
    if let Some(why) = wrong_arch(&r.url) {
        return Err(why);
    }
    Ok(r)
}

fn newest_of(m: &Manifest) -> Result<Release, String> {
    match (m.source.github.is_some(), m.source.format.as_deref()) {
        (true, _) => newest_github(m),
        (false, Some("electron")) => newest_electron(m),
        (false, Some("apt")) => newest_apt(m),
        (false, Some("json")) => newest_json(m),
        (false, Some("redirect")) => newest_redirect(m),
        (false, Some("page")) => newest_page(m),
        (false, f) => Err(format!("no source.github, and no known source.format ({f:?})")),
    }
}

/// electron-updater's latest-linux.yml: `version:`, then `files:` with `- url:` and `sha512:`.
/// Read line by line: the format is flat, and a YAML library would be a dependency for 20 lines.
fn newest_electron(m: &Manifest) -> Result<Release, String> {
    let feed = m.source.feed.as_deref().ok_or("no source.feed")?;
    let suffix = m.source.file.as_deref().ok_or("no source.file")?;
    let body = run_text("curl", &["-fsSL", "-m", "30", "--", feed]).ok_or_else(|| format!("could not read {feed}"))?;
    let (mut version, mut files) = (None, vec![]);
    let mut cur: Option<(String, Option<String>)> = None;
    for line in body.lines() {
        let t = line.trim();
        if let Some(v) = line.strip_prefix("version:") {
            version = Some(v.trim().trim_matches(['"', '\'']).to_string());
        } else if let Some(u) = t.strip_prefix("- url:") {
            if let Some(c) = cur.take() {
                files.push(c);
            }
            cur = Some((u.trim().to_string(), None));
        } else if let (Some(h), Some(c)) = (t.strip_prefix("sha512:"), cur.as_mut()) {
            c.1 = Some(h.trim().to_string());
        } else if !line.starts_with(' ')
            && !t.starts_with('-')
            && let Some(c) = cur.take()
        {
            files.push(c);
        }
    }
    files.extend(cur);
    let version = version.ok_or_else(|| format!("{feed}: no version line"))?;
    let (url, sha) = files
        .into_iter()
        .find(|(u, _)| u.ends_with(suffix))
        .ok_or_else(|| format!("{feed}: no file ending in {suffix}"))?;
    let url =
        if url.starts_with("http") { url } else { format!("{}/{url}", feed.rsplit_once('/').map_or(feed, |x| x.0)) };
    Ok(Release { tag: version, url, hash: sha.map_or(Hash::None, Hash::Sha512B64) })
}

/// A vendor's own JSON: the version and the download URL come from JSON pointers in the manifest.
fn newest_json(m: &Manifest) -> Result<Release, String> {
    let s = &m.source;
    let feed = s.feed.as_deref().ok_or("no source.feed")?;
    let body = run_text("curl", &["-fsSL", "-m", "30", "--", feed]).ok_or_else(|| format!("could not read {feed}"))?;
    let j: Value = serde_json::from_str(&body).map_err(|e| format!("{feed}: {e}"))?;
    let at = |ptr: &str| -> Result<String, String> {
        match j.pointer(ptr) {
            Some(Value::String(x)) => Ok(x.clone()),
            Some(Value::Number(n)) => Ok(n.to_string()),
            _ => Err(format!("{feed}: nothing at {ptr}")),
        }
    };
    let version = at(s.version.as_deref().ok_or("no source.version pointer")?)?;
    let url = fill_url(s.url.as_deref().ok_or("no source.url template")?, &at)?;
    plain_url(&url)?;
    let hash = if let Some(p) = &s.sha256 {
        Hash::Sha256Hex(at(p)?)
    } else if let Some(h) = &s.size_header {
        let head = run_text("curl", &["-fsSI", "-m", "30", "--", &url])
            .ok_or_else(|| format!("could not read the headers of {url}"))?;
        let n = head
            .lines()
            .find_map(|l| {
                l.split_once(':').filter(|(k, _)| k.trim().eq_ignore_ascii_case(h)).map(|(_, v)| v.trim().to_string())
            })
            .and_then(|v| v.parse().ok())
            .ok_or_else(|| format!("{url}: no {h} header"))?;
        Hash::Size(n)
    } else {
        Hash::None
    };
    Ok(Release { tag: version, url, hash })
}

/// Each {pointer} in the URL template, filled with the feed's value. A value is part of the address the manifest
/// names, so it may not climb out of the template's folder ("../../other-bucket/x").
fn fill_url(template: &str, at: &dyn Fn(&str) -> Result<String, String>) -> Result<String, String> {
    let mut url = String::new();
    let mut rest = template;
    while let Some(i) = rest.find('{') {
        let j = rest[i..].find('}').ok_or("unclosed { in source.url")? + i;
        url.push_str(&rest[..i]);
        let v = at(&rest[i + 1..j])?;
        // %2e is a dot to curl too.
        if v.to_lowercase().replace("%2e", ".").split(['/', '\\']).any(|p| p == "..") {
            return Err(format!("the feed's value for the download address climbs out of its folder: {v:?}"));
        }
        url.push_str(&v);
        rest = &rest[j + 1..];
    }
    url.push_str(rest);
    Ok(url)
}

/// A "latest" link that redirects to the newest file (Discord, Zoom). The version is read from
/// where it lands; the size from the headers is the only check the vendor offers.
fn newest_redirect(m: &Manifest) -> Result<Release, String> {
    let link = m.source.feed.as_deref().ok_or("no source.feed")?;
    let (url, size) = follow(link)?;
    let tag = version_in_url(&url).ok_or_else(|| format!("{link} leads to {url}, which has no version in it"))?;
    Ok(Release { tag, url, hash: size.map_or(Hash::None, Hash::Size) })
}

/// Follow redirects with HEAD requests: (the final URL, its Content-Length).
pub(super) fn follow(link: &str) -> Result<(String, Option<u64>), String> {
    let out =
        run_text("curl", &["-fsSIL", "-m", "30", "-A", "Mozilla/5.0", "-w", "\nURL:%{url_effective}", "--", link])
            .ok_or_else(|| format!("could not reach {link}"))?;
    let url =
        out.lines().rev().find_map(|l| l.strip_prefix("URL:")).ok_or("curl gave no final URL")?.trim().to_string();
    let size = out
        .lines()
        .filter_map(|l| {
            l.split_once(':')
                .filter(|(k, _)| k.trim().eq_ignore_ascii_case("content-length"))
                .map(|(_, v)| v.trim().to_string())
        })
        .next_back()
        .and_then(|v| v.parse().ok())
        .filter(|n| *n > 1000); // a redirect page, not the file
    Ok((url, size))
}

/// A download page that lists the files: the newest link matching `file`, e.g.
/// "windscribe_{version}_amd64_fedora.rpm". Pages that build their links with JavaScript show none.
fn newest_page(m: &Manifest) -> Result<Release, String> {
    let page = m.source.feed.as_deref().ok_or("no source.feed")?;
    let pat = m.source.file.as_deref().ok_or("no source.file pattern")?;
    let html = run_text("curl", &["-fsSL", "-m", "30", "-A", "Mozilla/5.0", "--", page])
        .ok_or_else(|| format!("could not read {page}"))?;
    let (url, tag) = page_links(&html, pat, page)
        .into_iter()
        .max_by(|a, b| key(&a.1).cmp(&key(&b.1)))
        .ok_or_else(|| format!("{page}: no link matches {pat}"))?;
    let (_, size) = follow(&url)?;
    Ok(Release { tag, url, hash: size.map_or(Hash::None, Hash::Size) })
}

/// Every link in `html` that matches `pat` ("name_{version}_amd64.rpm"): (absolute URL, version).
pub(super) fn page_links(html: &str, pat: &str, page: &str) -> Vec<(String, String)> {
    let Some((pre, post)) = pat.split_once("{version}") else { return vec![] };
    if pre.is_empty() {
        return vec![];
    }
    let mut out = vec![];
    let mut off = 0;
    while let Some(i) = html[off..].find(pre) {
        let v0 = off + i + pre.len();
        let v1 = v0 + html[v0..].bytes().take_while(|c| c.is_ascii_digit() || *c == b'.').count();
        off = v0;
        let ver = html[v0..v1].trim_end_matches('.');
        if ver.is_empty() || !html[v0 + ver.len()..].starts_with(post) {
            continue;
        }
        let end = v0 + ver.len() + post.len();
        let start = html[..off - pre.len()].rfind(['"', '\'', '(', '>', ' ', '=', '\n']).map_or(0, |x| x + 1);
        let link = &html[start..end];
        let abs = if link.starts_with("http") {
            link.to_string()
        } else if let Some(r) = link.strip_prefix("//") {
            format!("https://{r}")
        } else if link.starts_with('/') {
            let origin: String = page.splitn(4, '/').take(3).collect::<Vec<_>>().join("/");
            format!("{origin}{link}")
        } else {
            format!("{}/{link}", page.rsplit_once('/').map_or(page, |x| x.0))
        };
        if !out.iter().any(|(u, _)| *u == abs) {
            out.push((abs, ver.to_string()));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_feeds_value_cannot_leave_the_template() {
        let with = |v: &'static str| move |_: &str| Ok(v.to_string());
        let t = "https://x.org/app/{/0/version}/app.tar.gz";
        assert_eq!(fill_url(t, &with("1.2.3")).unwrap(), "https://x.org/app/1.2.3/app.tar.gz");
        assert!(fill_url(t, &with("1..2")).is_ok());
        for bad in ["../../evil", "..", "1/%2e%2E/x", "a\\..\\b"] {
            assert!(fill_url(t, &with(bad)).is_err(), "{bad}");
        }
        assert!(plain_url("https://x.org/a").is_ok());
        for bad in
            ["-o/home/u/.bashrc", "http://x.org/a", "file:///etc/passwd", "https://x.org/a b", "https://x.org/a\nb", ""]
        {
            assert!(plain_url(bad).is_err(), "{bad}");
        }
    }
}
