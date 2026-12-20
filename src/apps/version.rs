//! Version numbers: which is newer, and where one sits in a name or a link.

/// Semver order: 1.0.3-nightly.1 < 1.0.3 < 1.0.4-nightly.1.
/// None for a tag that is not a version.
type Key = (Vec<u64>, u8, Vec<(u8, u64, String)>);

pub(super) fn key(tag: &str) -> Option<Key> {
    let t = tag.trim().trim_start_matches('v');
    let (core, pre) = match t.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (t, None),
    };
    let n: Vec<u64> = core.split('.').map(|x| x.parse().ok()).collect::<Option<_>>()?;
    if !(2..=4).contains(&n.len()) {
        return None;
    }
    let mut n = n;
    n.resize(4, 0); // 1.0 == 1.0.0
    let Some(pre) = pre else { return Some((n, 1, vec![])) };
    let ids = pre
        .split('.')
        .map(|p| match p.parse::<u64>() {
            Ok(x) => (0, x, String::new()),
            Err(_) => (1, 0, p.to_string()),
        })
        .collect();
    Some((n, 0, ids))
}

/// How `a` compares with `b`: None when the order is not known (a tag that is not a version, such as
/// "android-beta-93"). Equal text is always Equal.
pub(super) fn order(a: &str, b: &str) -> Option<std::cmp::Ordering> {
    if a.trim().trim_start_matches('v') == b.trim().trim_start_matches('v') {
        return Some(std::cmp::Ordering::Equal);
    }
    Some(key(a)?.cmp(&key(b)?))
}

/// Where a version number sits in a text: "windscribe_2.25.8_amd64" -> the bytes of "2.25.8".
/// At least one dot; digits glued to letters (x86_64, amd64, dl2) do not count.
pub(super) fn find_version(s: &str) -> Option<(usize, usize)> {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let starts = b[i].is_ascii_digit()
            && (i == 0
                || !b[i - 1].is_ascii_alphanumeric()
                || (b[i - 1] == b'v' && (i < 2 || !b[i - 2].is_ascii_alphanumeric())));
        if !starts {
            i += 1;
            continue;
        }
        let (mut j, mut dots) = (i, 0);
        while j < b.len() && (b[j].is_ascii_digit() || (b[j] == b'.' && j + 1 < b.len() && b[j + 1].is_ascii_digit())) {
            dots += usize::from(b[j] == b'.');
            j += 1;
        }
        if dots > 0 {
            return Some((i, j));
        }
        i = j.max(i + 1);
    }
    None
}

/// The version in a download URL: in the file name if it has one (windscribe_2.25.8_amd64.rpm),
/// else in the path (discord .../1.0.169/Discord.tar.gz).
pub fn version_in_url(url: &str) -> Option<String> {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    let file = path.rsplit('/').next().unwrap_or(path);
    find_version(file).map(|(a, b)| file[a..b].to_string()).or_else(|| {
        let p = path.split_once("://").map_or(path, |x| x.1);
        let p = p.split_once('/').map_or("", |x| x.1); // not the host name
        let mut last = None;
        let mut off = 0;
        while let Some((a, b)) = find_version(&p[off..]) {
            last = Some(p[off + a..off + b].to_string());
            off += b;
        }
        last
    })
}

#[cfg(test)]
mod tests {
    use super::super::check::sure;
    use super::super::sources::page_links;
    use super::*;
    use serde_json::json;

    /// Only a known order counts: two versions that merely differ could be a downgrade (review 16.11.2026).
    /// Nothing installed: anything is newer. (check_one asks `order` itself.)
    fn newer(want: &str, have: Option<&str>) -> bool {
        have.is_none_or(|h| order(want, h) == Some(std::cmp::Ordering::Greater))
    }

    #[test]
    fn version_order() {
        assert!(newer("v1.0.3", Some("v1.0.3-nightly.1158")));
        assert!(newer("v1.0.4-nightly.12", Some("v1.0.3")));
        assert!(!newer("v1.0.3-nightly.9", Some("v1.0.3")));
        assert!(newer("v0.1.10-nightly.20261113.4643", Some("v0.1.10-nightly.20261113.4630")));
        assert!(newer("0.17.2", Some("0.17.1")));
        assert!(!newer("v0.17.1", Some("0.17.1")));
        assert!(newer("1.0.0", None));
        assert!(key("android-beta-93").is_none());
        // Order unknown: never "newer", so never a silent downgrade. Equal text is equal.
        assert!(!newer("android-beta-93", Some("android-beta-94")));
        assert!(!newer("android-beta-94", Some("android-beta-93")));
        assert!(!newer("1.2.3", Some("nightly-abc")));
        assert!(!newer("nightly-abc", Some("1.2.3")));
        assert_eq!(order("android-beta-93", "android-beta-94"), None);
        assert_eq!(order("weird", "weird"), Some(std::cmp::Ordering::Equal));
        assert_eq!(order("v2.0", "2.0.0"), Some(std::cmp::Ordering::Equal));
        assert_eq!(order("1.0.3-nightly.9", "1.0.3"), Some(std::cmp::Ordering::Less));
        assert!(sure(&json!({"id": "a"})));
        assert!(!sure(&json!({"id": "a", "unsure": true})));
    }

    #[test]
    fn versions_in_links() {
        assert_eq!(
            version_in_url("https://stable.dl2.discordapp.net/distro/app/stable/linux/x64/1.0.169/Discord.tar.gz")
                .as_deref(),
            Some("1.0.169")
        );
        assert_eq!(
            version_in_url("https://cdn.zoom.us/prod/7.2.5.6661/zoom_x86_64.rpm").as_deref(),
            Some("7.2.5.6661")
        );
        assert_eq!(version_in_url("https://x.org/dl/windscribe_2.25.8_amd64_fedora.rpm").as_deref(), Some("2.25.8"));
        assert_eq!(version_in_url("https://x.org/latest/app_x86_64.rpm"), None);
        assert!(newer("7.2.6.100", Some("7.2.5.6661")));
        assert!(newer("1.0.170", Some("1.0.169")));
        let html = r#"<a href="/files/app_1.2.0_amd64.rpm">old</a> <a href='https://cdn.x.org/files/app_1.10.0_amd64.rpm'>new</a>"#;
        let got = page_links(html, "app_{version}_amd64.rpm", "https://x.org/download");
        assert_eq!(
            got,
            vec![
                ("https://x.org/files/app_1.2.0_amd64.rpm".into(), "1.2.0".into()),
                ("https://cdn.x.org/files/app_1.10.0_amd64.rpm".into(), "1.10.0".into())
            ]
        );
    }
}
