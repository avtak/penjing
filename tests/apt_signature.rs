//! An apt repository whose InRelease has a bad signature, while Release with Release.gpg is good (Claude Desktop's,
//! 18.12.2026): the good pair is used. When both are bad, the check stops. A stand-in curl serves local files for
//! https://repo.test, and the key is a throwaway one made here: no network, and ~/.gnupg is never touched.

use std::path::Path;
use std::process::Command;

fn gpg(home: &Path, args: &[&str]) {
    let st = Command::new("gpg")
        .args(["--batch", "--quiet", "--yes", "--pinentry-mode", "loopback", "--passphrase", ""])
        .args(args)
        .env("GNUPGHOME", home)
        .status()
        .unwrap();
    assert!(st.success(), "gpg {args:?}");
}

fn sha256(p: &Path) -> String {
    let out = Command::new("sha256sum").arg(p).output().unwrap();
    String::from_utf8_lossy(&out.stdout).split_whitespace().next().unwrap().to_string()
}

/// Builds the repository in `dir`, a folder of its own for each call, and returns the check's JSON for the app.
/// gpg's agent for the keys lives on in their folder and ends when that is deleted: with one folder for both calls the
/// second sometimes met the dying agent of the first ("No agent running", two release builds of 22.12.2026).
fn check(dir: &Path, good_pair: bool) -> serde_json::Value {
    let keys = dir.join("gnupg");
    std::fs::create_dir_all(&keys).unwrap();
    std::fs::set_permissions(&keys, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    gpg(&keys, &["--quick-gen-key", "Penjing Test <test@invalid>", "ed25519", "sign", "never"]);
    let colons =
        Command::new("gpg").args(["--batch", "--with-colons", "--list-keys"]).env("GNUPGHOME", &keys).output().unwrap();
    let fpr = String::from_utf8_lossy(&colons.stdout)
        .lines()
        .find_map(|l| l.strip_prefix("fpr:").map(|r| r.split(':').nth(8).unwrap().to_string()))
        .unwrap();
    let repo = dir.join("repo");
    let d = repo.join("dists/stable");
    // This computer's own list, as penjing asks for it when the manifest names none.
    let arch = if cfg!(target_arch = "aarch64") { "arm64" } else { "amd64" };
    std::fs::create_dir_all(d.join(format!("main/binary-{arch}"))).unwrap();
    gpg(&keys, &["--armor", "--export", "-o", &repo.join("key.asc").to_string_lossy()]);
    let packages = d.join(format!("main/binary-{arch}/Packages"));
    std::fs::write(
        &packages,
        format!(
            "Package: sigtest\nVersion: 2.0.0\nFilename: pool/sigtest_2.0.0_{arch}.deb\nSHA256: {}\n\n",
            "0".repeat(64)
        ),
    )
    .unwrap();
    let size = std::fs::metadata(&packages).unwrap().len();
    let release = d.join("Release");
    std::fs::write(
        &release,
        format!("Codename: stable\nSHA256:\n {} {size} main/binary-{arch}/Packages\n", sha256(&packages)),
    )
    .unwrap();
    // InRelease signed, then its text changed: a bad signature from the right key.
    gpg(&keys, &["--clearsign", "-o", &d.join("InRelease").to_string_lossy(), &release.to_string_lossy()]);
    let inrelease =
        std::fs::read_to_string(d.join("InRelease")).unwrap().replace("Codename: stable", "Codename: stab1e");
    std::fs::write(d.join("InRelease"), inrelease).unwrap();
    gpg(
        &keys,
        &["--armor", "--detach-sign", "-o", &d.join("Release.gpg").to_string_lossy(), &release.to_string_lossy()],
    );
    let _ = Command::new("gpgconf").args(["--kill", "gpg-agent"]).env("GNUPGHOME", &keys).status();
    if !good_pair {
        std::fs::write(&release, std::fs::read_to_string(&release).unwrap() + "Label: changed\n").unwrap();
    }

    let home = dir.join("home");
    std::fs::create_dir_all(home.join(".local/share/sigtest")).unwrap();
    std::fs::write(home.join(".local/share/sigtest/VERSION"), "1.0.0\n").unwrap();
    std::fs::create_dir_all(dir.join("apps")).unwrap();
    let url = "https://repo.test";
    // The stand-in curl: the file after -o gets the local copy of the last argument, the address; none is error 22.
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(
        bin.join("curl"),
        format!(
            "#!/bin/sh\nout=\nfor a; do [ \"$prev\" = -o ] && out=$a; prev=$a; done\nsrc={}/${{prev#https://repo.test/}}\n[ -f \"$src\" ] || exit 22\ncp \"$src\" \"$out\"\n",
            repo.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(bin.join("curl"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    std::fs::write(
        dir.join("apps/sigtest.toml"),
        format!(
            "id = \"sigtest\"\nname = \"Sig Test\"\n\n[source]\nformat = \"apt\"\nfeed = \"{url}\"\npackage = \"sigtest\"\n\
             key_url = \"{url}/key.asc\"\nkey_fingerprint = \"{fpr}\"\n\n\
             [install]\nkind = \"deb-unpack\"\nfrom = \"usr/lib/sigtest\"\npath = \"~/.local/share/sigtest\"\nexec = \"sigtest\"\n\
             version_file = \"~/.local/share/sigtest/VERSION\"\n"
        ),
    )
    .unwrap();
    let mut c = Command::new(env!("CARGO_BIN_EXE_penjing"));
    c.args(["check", "-p", "github-release", "--json"]).env("HOME", &home).env("PENJING_APPS_PATH", dir.join("apps"));
    c.env("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default()));
    c.env_remove("XDG_STATE_HOME").env_remove("XDG_CONFIG_HOME").env_remove("XDG_DATA_HOME");
    let out = c.output().unwrap();
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&out.stdout)))
}

#[test]
fn a_bad_inrelease_falls_back_to_a_good_release_pair_only() {
    let dir = std::env::temp_dir().join(format!("penjing-aptsig-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let v = check(&dir.join("good"), true);
    let text = v.to_string();
    assert!(text.contains("2.0.0") && !text.contains("not signed"), "the good pair is used: {v}");

    let v = check(&dir.join("bad"), false);
    let r = &v["plugins"][0]["result"];
    let e = r["errors"]
        .as_array()
        .and_then(|a| a.iter().find(|e| e["id"] == "sigtest"))
        .unwrap_or_else(|| panic!("no error: {v}"));
    assert!(e["error"].as_str().unwrap().contains("InRelease is not signed by the pinned key"), "{e}");
    assert!(!v.to_string().contains("2.0.0"), "nothing offered: {v}");
    let _ = std::fs::remove_dir_all(&dir);
}
