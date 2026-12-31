//! What the engine found behind a link or a file (`penjing add LINK --json`): a drafted manifest, a vendor's
//! repository, or an app on Flathub.

use crate::model::{b, err, os, s, vs};
use serde::Deserialize;

/// `penjing add LINK --json`: a drafted manifest, or an error.
#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Added {
    #[serde(deserialize_with = "err")]
    pub error: Option<String>,
    #[serde(deserialize_with = "s")]
    pub toml: String,
    #[serde(deserialize_with = "s")]
    pub id: String,
    #[serde(deserialize_with = "vs")]
    pub notes: Vec<String>,
    #[serde(deserialize_with = "b")]
    pub installed: bool,
    #[serde(deserialize_with = "os")]
    pub file: Option<String>,
    /// A vendor's official signed repository, in place of a manifest (`toml` is then empty).
    pub repo: Option<RepoDraft>,
    /// Its logo, as a file the window can draw.
    #[serde(deserialize_with = "os")]
    pub icon: Option<String>,
    /// An app on Flathub, in place of a manifest too.
    pub flathub: Option<crate::flathub::FlathubApp>,
}

/// `penjing add LINK --json` for a vendor in repos/vendors.toml: its repository on this system.
#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct RepoDraft {
    #[serde(deserialize_with = "s")]
    pub id: String,
    #[serde(deserialize_with = "s")]
    pub name: String,
    #[serde(deserialize_with = "s")]
    pub package: String,
    #[serde(deserialize_with = "s")]
    pub url: String,
    #[serde(deserialize_with = "s")]
    pub suite: String,
    #[serde(deserialize_with = "s")]
    pub components: String,
    #[serde(deserialize_with = "s")]
    pub key_url: String,
    #[serde(deserialize_with = "vs")]
    pub fingerprints: Vec<String>,
    #[serde(deserialize_with = "s")]
    pub file: String,
    #[serde(deserialize_with = "b")]
    pub added: bool,
    #[serde(deserialize_with = "b")]
    pub installed: bool,
    #[serde(deserialize_with = "os")]
    pub version: Option<String>,
    #[serde(deserialize_with = "os")]
    pub existing: Option<String>,
    /// Why penjing will not install through it (a vendor file with signature checks off); no button then.
    #[serde(deserialize_with = "os")]
    pub blocked: Option<String>,
}

/// A key fingerprint as gpg prints it: groups of four, two halves ("06B5 EA2F ... A877 2835").
pub fn fingerprint_groups(f: &str) -> String {
    let g: Vec<String> = f.as_bytes().chunks(4).map(|c| String::from_utf8_lossy(c).into_owned()).collect();
    if g.len() == 10 { format!("{}  {}", g[..5].join(" "), g[5..].join(" ")) } else { g.join(" ") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::parse;

    #[test]
    fn repo_draft() {
        let j = r#"{"id":"anydesk","installed":false,"notes":["a"],"repo":{"id":"anydesk","name":"AnyDesk","package":"anydesk",
            "url":"https://rpm.anydesk.com/fedora/$basearch/","suite":"","components":"","key_url":"https://keys.anydesk.com/repos/RPM-GPG-KEY",
            "fingerprints":["06B5EA2FAE208E7CDA9761DCA2FB21D5A8772835"],"file":"/etc/yum.repos.d/penjing-anydesk.repo",
            "added":false,"installed":true,"version":"8.1.0","existing":null}}"#;
        let a: Added = parse(j.as_bytes()).unwrap();
        assert!(a.toml.is_empty() && a.error.is_none());
        let r = a.repo.unwrap();
        assert_eq!((r.id.as_str(), r.version.as_deref(), r.existing), ("anydesk", Some("8.1.0"), None));
        assert_eq!(fingerprint_groups(&r.fingerprints[0]), "06B5 EA2F AE20 8E7C DA97  61DC A2FB 21D5 A877 2835");
        // A manifest draft has no repo.
        let m: Added = parse(br#"{"toml":"id = \"x\"","id":"x","notes":[]}"#).unwrap();
        assert!(m.repo.is_none());
    }
}
