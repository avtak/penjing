//! An apt repository as a source, checked from the signing key down to the file.

use super::download::verify;
use super::exec::{gpg, private_dir, sh_quiet, state_dir};
use super::manifest::Manifest;
use super::sources::{Hash, Release};
use super::version::key;
use std::process::{Command, Stdio};

/// An apt repository, checked the whole chain down: the key has the published fingerprint, it signed
/// InRelease (or Release, with its signature in Release.gpg, as apt also accepts), Release holds the hash of
/// Packages, and Packages holds the hash of the .deb.
pub(super) fn newest_apt(m: &Manifest) -> Result<Release, String> {
    let s = &m.source;
    let repo = s.feed.as_deref().ok_or("no source.feed")?.trim_end_matches('/');
    let pkg = s.package.as_deref().ok_or("no source.package")?;
    let arch = s.arch.as_deref().unwrap_or("amd64");
    let dist = s.dist.as_deref().unwrap_or("stable");
    let want_fpr = s.key_fingerprint.as_deref().ok_or("no source.key_fingerprint")?.replace(' ', "");
    let work = private_dir(&state_dir(), &format!("apt-{}-", m.id))?;
    let gnupg = work.join("gnupg"); // never touch ~/.gnupg
    {
        use std::os::unix::fs::DirBuilderExt;
        if let Err(e) = std::fs::DirBuilder::new().mode(0o700).create(&gnupg) {
            let _ = std::fs::remove_dir_all(&work);
            return Err(format!("{}: {e}", gnupg.display()));
        }
    }
    let result = (|| {
        let w = |f: &str| work.join(f).to_string_lossy().into_owned();
        sh_quiet(
            "curl",
            &["-fsSL", "-m", "30", "-o", &w("key.asc"), s.key_url.as_deref().ok_or("no source.key_url")?],
        )?;
        let show = Command::new("gpg")
            .args(["--batch", "--quiet", "--show-keys", "--with-colons", &w("key.asc")])
            .env("GNUPGHOME", &gnupg)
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
        let fpr =
            shown.lines().find_map(|l| l.strip_prefix("fpr:").map(|r| r.split(':').nth(8).unwrap_or("").to_string()));
        if fpr.as_deref() != Some(want_fpr.as_str()) {
            return Err(format!("signing key fingerprint is {fpr:?}, expected {want_fpr}. Stopping."));
        }
        gpg(&gnupg, &["--batch", "--quiet", "--yes", "--dearmor", "-o", &w("key.gpg"), &w("key.asc")])?;
        // InRelease is Release with the signature inside. A repository may publish only Release and Release.gpg
        // (Claude Desktop's since 12.2026); apt takes either. Only a missing InRelease falls back: one that is there
        // and fails its signature stops.
        let inline =
            sh_quiet("curl", &["-fsSL", "-m", "30", "-o", &w("InRelease"), &format!("{repo}/dists/{dist}/InRelease")])
                .is_ok();
        let mut gpgv = Command::new("gpgv");
        gpgv.args(["--keyring", &w("key.gpg")]).env("GNUPGHOME", &gnupg).stdout(Stdio::null()).stderr(Stdio::null());
        if inline {
            gpgv.args(["--output", &w("Release"), &w("InRelease")]);
        } else {
            sh_quiet("curl", &["-fsSL", "-m", "30", "-o", &w("Release"), &format!("{repo}/dists/{dist}/Release")])
                .map_err(|_| format!("the repository has neither InRelease nor Release at {repo}/dists/{dist}/"))?;
            sh_quiet(
                "curl",
                &["-fsSL", "-m", "30", "-o", &w("Release.gpg"), &format!("{repo}/dists/{dist}/Release.gpg")],
            )
            .map_err(|_| "the repository's Release has no signature (Release.gpg). Stopping.".to_string())?;
            gpgv.args([&w("Release.gpg"), &w("Release")]);
        }
        let mut good = gpgv.status().map_err(|e| format!("gpgv: {e}"))?.success();
        if !good && inline {
            // 18.12.2026: Claude Desktop's InRelease carried a bad signature (signed as binary data, not as text),
            // while its Release with Release.gpg, signed by the same pinned key, was good. Only that pair is read on.
            let _ = std::fs::remove_file(w("Release"));
            let pair =
                sh_quiet("curl", &["-fsSL", "-m", "30", "-o", &w("Release"), &format!("{repo}/dists/{dist}/Release")])
                    .is_ok()
                    && sh_quiet(
                        "curl",
                        &["-fsSL", "-m", "30", "-o", &w("Release.gpg"), &format!("{repo}/dists/{dist}/Release.gpg")],
                    )
                    .is_ok();
            good = pair
                && Command::new("gpgv")
                    .args(["--keyring", &w("key.gpg"), &w("Release.gpg"), &w("Release")])
                    .env("GNUPGHOME", &gnupg)
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .is_ok_and(|s| s.success());
            if good {
                eprintln!(
                    "Note: {}'s InRelease has a bad signature; its Release and Release.gpg are signed by the pinned key, so those are used.",
                    m.name
                );
            }
        }
        if !good {
            let f = if inline { "InRelease" } else { "Release" };
            return Err(format!("{f} is not signed by the pinned key. Stopping."));
        }
        let release = std::fs::read_to_string(w("Release")).map_err(|e| e.to_string())?;
        let index = format!("main/binary-{arch}/Packages");
        let mut in_sha = false;
        let mut pk_sha = None;
        for l in release.lines() {
            if l.starts_with("SHA256:") {
                in_sha = true;
            } else if !l.starts_with(' ') {
                in_sha = false;
            } else if in_sha {
                let f: Vec<&str> = l.split_whitespace().collect();
                if f.len() == 3 && f[2] == index {
                    pk_sha = Some(f[0].to_string());
                }
            }
        }
        let pk_sha = pk_sha.ok_or("no SHA256 for the Packages index in Release")?;
        sh_quiet("curl", &["-fsSL", "-m", "30", "-o", &w("Packages"), &format!("{repo}/dists/{dist}/{index}")])?;
        if !verify(&work.join("Packages"), &Hash::Sha256Hex(pk_sha))? {
            return Err("Packages index hash mismatch. Stopping.".into());
        }
        let packages = std::fs::read_to_string(w("Packages")).map_err(|e| e.to_string())?;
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
        best.ok_or_else(|| format!("{pkg} is not in {repo}"))
    })();
    let _ = std::fs::remove_dir_all(&work);
    result
}
