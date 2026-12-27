//! An apt repository as a source, checked from the signing key down to the file.

use super::download::verify;
use super::exec::{gpg, private_dir, sh_quiet, state_dir};
use super::manifest::Manifest;
use super::sources::{Hash, Release, plain_url};
use super::version::key;
use std::path::PathBuf;
use std::process::{Command, Stdio};

/// An apt repository, checked the whole chain down: the key has the published fingerprint, it signed
/// InRelease (or Release, with its signature in Release.gpg, as apt also accepts), Release holds the hash of
/// Packages, and Packages holds the hash of the .deb.
pub(super) fn newest_apt(m: &Manifest) -> Result<Release, String> {
    let s = &m.source;
    let repo = s.feed.as_deref().ok_or("no source.feed")?.trim_end_matches('/');
    let pkg = s.package.as_deref().ok_or("no source.package")?;
    let arch = s.arch.as_deref().unwrap_or(if cfg!(target_arch = "aarch64") { "arm64" } else { "amd64" });
    let dist = s.dist.as_deref().unwrap_or("stable");
    let want_fpr = s.key_fingerprint.as_deref().ok_or("no source.key_fingerprint")?.replace(' ', "");
    let key_url = s.key_url.as_deref().ok_or("no source.key_url")?;
    let work = Work::new(&m.id)?;
    work.fetch_key(key_url, &want_fpr)?;
    work.fetch_release(&format!("{repo}/dists/{dist}"), &m.name)?;
    let packages = work.fetch_packages(&format!("{repo}/dists/{dist}"), &format!("main/binary-{arch}/Packages"))?;
    best_package(&packages, repo, pkg).ok_or_else(|| format!("{pkg} is not in {repo}"))
}

/// The folder one check works in, with a keyring of its own (never ~/.gnupg). Gone when the check ends, however it ends.
struct Work {
    dir: PathBuf,
    gnupg: PathBuf,
}

impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Work {
    fn new(id: &str) -> Result<Work, String> {
        use std::os::unix::fs::DirBuilderExt;
        let dir = private_dir(&state_dir(), &format!("apt-{id}-"))?;
        let work = Work { gnupg: dir.join("gnupg"), dir };
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&work.gnupg)
            .map_err(|e| format!("{}: {e}", work.gnupg.display()))?;
        Ok(work)
    }

    fn file(&self, name: &str) -> String {
        self.dir.join(name).to_string_lossy().into_owned()
    }

    fn get(&self, name: &str, url: &str) -> Result<(), String> {
        plain_url(url)?;
        sh_quiet("curl", &["-fsSL", "-m", "30", "-o", &self.file(name), "--", url])
    }

    /// The signing key, as key.gpg: exactly one key, the pinned one.
    fn fetch_key(&self, url: &str, want_fpr: &str) -> Result<(), String> {
        self.get("key.asc", url)?;
        let show = Command::new("gpg")
            .args(["--batch", "--quiet", "--show-keys", "--with-colons", &self.file("key.asc")])
            .env("GNUPGHOME", &self.gnupg)
            .stderr(Stdio::null())
            .output()
            .map_err(|e| format!("gpg: {e}"))?;
        let shown = String::from_utf8_lossy(&show.stdout);
        // The whole file becomes the keyring gpgv trusts, so it must hold exactly one key: the pinned one.
        // A second key would also be trusted, and a hacked server could sign with it (review 16.11.2026).
        let keys = shown.lines().filter(|l| l.starts_with("pub:")).count();
        if keys != 1 {
            return Err(format!("the signing key file holds {keys} keys, expected exactly 1 ({want_fpr}). Stopping."));
        }
        let fpr = shown.lines().find_map(|l| l.strip_prefix("fpr:").map(|r| r.split(':').nth(8).unwrap_or("")));
        if fpr != Some(want_fpr) {
            return Err(format!("signing key fingerprint is {fpr:?}, expected {want_fpr}. Stopping."));
        }
        let (bin, asc) = (self.file("key.gpg"), self.file("key.asc"));
        gpg(&self.gnupg, &["--batch", "--quiet", "--yes", "--dearmor", "-o", &bin, &asc])
    }

    /// Whether the pinned key made this signature. `args`: what gpgv reads after the keyring.
    fn signed(&self, args: &[&str]) -> Result<bool, String> {
        Command::new("gpgv")
            .args(["--keyring", &self.file("key.gpg")])
            .args(args)
            .env("GNUPGHOME", &self.gnupg)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .map_err(|e| format!("gpgv: {e}"))
    }

    /// The repository's Release file, signed by the pinned key.
    ///
    /// InRelease is Release with the signature inside. A repository may publish only Release and Release.gpg
    /// (Claude Desktop's since 12.2026); apt takes either. A missing InRelease falls back to that pair. So does one
    /// with a bad signature: on 18.12.2026 Claude Desktop's InRelease was signed as binary data, not as text, while
    /// its Release with Release.gpg, signed by the same pinned key, was good. Only that pair is read on then.
    fn fetch_release(&self, dist: &str, name: &str) -> Result<(), String> {
        let (release, inrelease, sig) = (self.file("Release"), self.file("InRelease"), self.file("Release.gpg"));
        if self.get("InRelease", &format!("{dist}/InRelease")).is_err() {
            self.get("Release", &format!("{dist}/Release"))
                .map_err(|_| format!("the repository has neither InRelease nor Release at {dist}/"))?;
            self.get("Release.gpg", &format!("{dist}/Release.gpg"))
                .map_err(|_| "the repository's Release has no signature (Release.gpg). Stopping.".to_string())?;
            return match self.signed(&[&sig, &release])? {
                true => Ok(()),
                false => Err("Release is not signed by the pinned key. Stopping.".into()),
            };
        }
        if self.signed(&["--output", &release, &inrelease])? {
            return Ok(());
        }
        let _ = std::fs::remove_file(&release);
        let pair = self.get("Release", &format!("{dist}/Release")).is_ok()
            && self.get("Release.gpg", &format!("{dist}/Release.gpg")).is_ok();
        if !(pair && self.signed(&[&sig, &release]).unwrap_or(false)) {
            return Err("InRelease is not signed by the pinned key. Stopping.".into());
        }
        // Once a run for each repository: the check and the update both read it, and two apps may share it. The update
        // is a process of its own, so plugin.rs says whether a check went before it.
        if std::env::var_os("PENJING_CHECKED").is_some() {
            return Ok(());
        }
        static TOLD: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
        let mut told = TOLD.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if !told.iter().any(|d| d == dist) {
            told.push(dist.to_string());
            eprintln!(
                "Note: {name}'s InRelease has a bad signature; its Release and Release.gpg are signed by the pinned key, so those are used."
            );
        }
        Ok(())
    }

    /// The package list `index`, with the hash the signed Release gives for it.
    fn fetch_packages(&self, dist: &str, index: &str) -> Result<String, String> {
        let release = std::fs::read_to_string(self.file("Release")).map_err(|e| e.to_string())?;
        let sha = index_hash(&release, index).ok_or("no SHA256 for the Packages index in Release")?;
        self.get("Packages", &format!("{dist}/{index}"))?;
        if !verify(&self.dir.join("Packages"), &Hash::Sha256Hex(sha))? {
            return Err("Packages index hash mismatch. Stopping.".into());
        }
        std::fs::read_to_string(self.file("Packages")).map_err(|e| e.to_string())
    }
}

/// The SHA-256 a Release file lists for `index` (" HASH SIZE NAME" lines under "SHA256:").
fn index_hash(release: &str, index: &str) -> Option<String> {
    let mut in_sha = false;
    let mut found = None;
    for l in release.lines() {
        if l.starts_with("SHA256:") {
            in_sha = true;
        } else if !l.starts_with(' ') {
            in_sha = false;
        } else if in_sha {
            let f: Vec<&str> = l.split_whitespace().collect();
            if f.len() == 3 && f[2] == index {
                found = Some(f[0].to_string());
            }
        }
    }
    found
}

/// The newest `pkg` in a Packages list.
fn best_package(packages: &str, repo: &str, pkg: &str) -> Option<Release> {
    let mut best: Option<Release> = None;
    for stanza in packages.split("\n\n") {
        let field = |k: &str| stanza.lines().find_map(|l| l.strip_prefix(k).map(|v| v.trim().to_string()));
        if field("Package:").as_deref() != Some(pkg) {
            continue;
        }
        let (Some(v), Some(f), Some(h)) = (field("Version:"), field("Filename:"), field("SHA256:")) else {
            continue;
        };
        let r = Release { tag: v, url: format!("{repo}/{f}"), hash: Hash::Sha256Hex(h) };
        // The highest version penjing can order wins. One it cannot order (an epoch "1:2.3", "~rc") never
        // beats one it can; among only such, the last listed wins, as the repository's newest is usually last.
        let better = match (best.as_ref(), key(&r.tag)) {
            (None, _) => true,
            (Some(b), Some(k)) => key(&b.tag).is_none_or(|bk| k > bk),
            (Some(b), None) => key(&b.tag).is_none(),
        };
        if better {
            best = Some(r);
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hash_is_the_one_under_sha256() {
        let r = "Codename: x\nMD5Sum:\n aaa 1 main/binary-amd64/Packages\nSHA256:\n bbb 1 main/binary-arm64/Packages\n ccc 1 main/binary-amd64/Packages\nSHA512:\n ddd 1 main/binary-amd64/Packages\n";
        assert_eq!(index_hash(r, "main/binary-amd64/Packages").as_deref(), Some("ccc"));
        assert_eq!(index_hash(r, "main/binary-i386/Packages"), None);
    }

    #[test]
    fn the_highest_known_version_wins() {
        let one = |v: &str| format!("Package: app\nVersion: {v}\nFilename: pool/{v}.deb\nSHA256: h\n");
        let list = |vs: &[&str]| vs.iter().map(|v| one(v)).collect::<Vec<_>>().join("\n");
        let best = |vs: &[&str]| best_package(&list(vs), "https://r", "app").map(|r| r.tag);
        assert_eq!(best(&["1.9.0", "1.10.0", "1.2.0"]).as_deref(), Some("1.10.0"));
        assert_eq!(best(&["1.0.0", "1:9.9"]).as_deref(), Some("1.0.0"), "an epoch cannot be ordered");
        assert_eq!(best(&["1:1", "1:2"]).as_deref(), Some("1:2"), "only such: the last");
        assert!(best_package(&one("1.0.0"), "https://r", "other").is_none());
    }
}
