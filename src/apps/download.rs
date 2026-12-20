//! Downloading a release and checking it: no hash, no install.

use super::exec::{cmd, sh};
use super::sources::{Hash, Release, plain_url};
use std::path::Path;

fn digest<D: sha2::Digest>(f: &mut std::fs::File) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut h = D::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            return Ok(h.finalize().to_vec());
        }
        h.update(&buf[..n]);
    }
}

/// Download to `dest`, checked against GitHub's SHA-256. No digest, no install.
/// Download to `dest`, checked against the hash the source publishes. No hash, no install.
pub(super) fn fetch(r: &Release, dest: &Path) -> Result<(), String> {
    if matches!(r.hash, Hash::None) {
        return Err(format!("The source gave no hash for {}. Stopping.", r.url));
    }
    let d = dest.to_string_lossy();
    eprintln!("Downloading {} ...", r.tag);
    plain_url(&r.url)?;
    sh("curl", &["-fL", "--progress-bar", "-o", &d, "--", &r.url])?;
    if matches!(r.hash, Hash::Size(_)) {
        eprintln!("Note: the vendor publishes no hash for this file. Only its size is checked.");
    }
    if !verify(dest, &r.hash)? {
        return Err(format!("Hash mismatch. Kept {d}, installed nothing."));
    }
    Ok(())
}

/// Whether an RPM may be installed as root, and if it needs `--allow-untrusted`.
/// Signed by a key rpm trusts: yes, signature checking on (false). Unsigned or unknown key: only with a
/// real published checksum (SHA-256 or SHA-512) that already matched (true). A size alone is no proof.
pub(super) fn rpm_trust(file: &Path, hash: &Hash) -> Result<bool, String> {
    let out = cmd("rpm").args(["-K", "--", &file.to_string_lossy()]).output().map_err(|e| format!("rpm: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout).to_lowercase();
    if out.status.success() && text.contains("signatures ok") {
        return Ok(false);
    }
    match hash {
        Hash::Sha256Hex(_) | Hash::Sha512B64(_) => {
            eprintln!(
                "Note: {} is not signed by a key this system trusts; its published checksum matched, so it is installed.",
                file.display()
            );
            Ok(true)
        }
        _ => Err(format!(
            "{} is not signed by a key this system trusts, and its source publishes no checksum. penjing will not install it as root. Kept the file.",
            file.display()
        )),
    }
}

/// True if the file matches the published hash. Hash::None never matches.
pub(super) fn verify(path: &Path, hash: &Hash) -> Result<bool, String> {
    use base64::Engine;
    let mut f = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(match hash {
        Hash::Sha256Hex(want) => {
            digest::<sha2::Sha256>(&mut f)?.iter().map(|b| format!("{b:02x}")).collect::<String>()
                == want.to_lowercase()
        }
        Hash::Sha512B64(want) => {
            base64::engine::general_purpose::STANDARD.encode(digest::<sha2::Sha512>(&mut f)?) == *want
        }
        Hash::Size(n) => std::fs::metadata(path).map_err(|e| e.to_string())?.len() == *n,
        Hash::None => false,
    })
}

#[cfg(test)]
mod tests {
    use super::super::sources::Hash;
    use super::*;

    #[test]
    fn hash_check() {
        let p = std::env::temp_dir().join(format!("penjing-hash-test-{}", std::process::id()));
        std::fs::write(&p, b"abc").unwrap();
        // Known digests of "abc".
        let s256 = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let s512 = "3a81oZNherrMQXNJriBBMRLm+k6JqX6iCp7u5ktV05ohkpkqJ0/BqDa6PCOj/uu9RU1EI2Q86A4qmslPpUyknw==";
        assert!(verify(&p, &Hash::Sha256Hex(s256.into())).unwrap());
        assert!(verify(&p, &Hash::Sha512B64(s512.into())).unwrap());
        assert!(!verify(&p, &Hash::Sha256Hex(s256.replace('b', "c"))).unwrap());
        assert!(!verify(&p, &Hash::Sha512B64(s512.replace('3', "4"))).unwrap());
        assert!(!verify(&p, &Hash::None).unwrap());

        // An unsigned file (this one is not even an RPM) as root: a checksum allows it, a size does not.
        // Only where rpm is (not on Ubuntu or Debian, where penjing installs no RPM).
        if crate::plugin::on_path("rpm") {
            assert!(rpm_trust(&p, &Hash::Size(3)).is_err());
            assert!(rpm_trust(&p, &Hash::None).is_err());
            assert!(rpm_trust(&p, &Hash::Sha256Hex(s256.into())).unwrap());
        }
        std::fs::remove_file(&p).unwrap();
    }
}
