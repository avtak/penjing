//! Looking into an archive, without unpacking it, to draft its manifest.

use super::assets::pattern;
use super::exec::{GUARD, cmd, private_dir, state_dir};
use std::path::{Path, PathBuf};

/// Bigger archives are not downloaded just to draft a manifest.
const INSPECT_MAX: u64 = 400 << 20;

/// The release asset (its name) that the user's downloaded archive is, by checksum, and where that file is.
pub(super) static LOCAL_ARCHIVE: std::sync::Mutex<Option<(String, PathBuf)>> = std::sync::Mutex::new(None);

/// A look that was stopped halfway (`stop_after`, a closed terminal) leaves its download behind: gone after a day.
fn drop_old_looks(state: &Path) {
    for e in std::fs::read_dir(state).into_iter().flatten().flatten() {
        let ours = e
            .file_name()
            .to_str()
            .and_then(|n| n.strip_prefix("add-"))
            .is_some_and(|h| h.len() == 16 && h.bytes().all(|b| b.is_ascii_hexdigit()));
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|d| d.as_secs() > 86_400);
        if ours && old && e.file_type().is_ok_and(|t| t.is_dir()) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// Download a release archive and list it (never unpacked): the folder to install (`.` for none, the version
/// as {version}) and the program in it. Err says why the two lines stay FILL IN.
pub(super) fn inspect_archive(url: &str, size: u64, id: &str, ver: &str) -> Result<(String, String), String> {
    // `penjing add FILE` with the release's own file (same SHA-256): list that one.
    let local = LOCAL_ARCHIVE
        .lock()
        .ok()
        .and_then(|l| l.clone())
        .filter(|(asset, p)| url.ends_with(&format!("/{asset}")) && p.is_file());
    if let Some((_, p)) = local {
        let list = list_archive(&p.to_string_lossy()).ok_or("Could not list the archive.")?;
        return archive_layout(&list, id, ver);
    }
    if !url.starts_with("https://") {
        return Err("No download link to look inside the archive.".into());
    }
    // For a suggestion (GUARD), an archive is looked into only up to 50 MB.
    let max = if GUARD.get().is_some() { 50 << 20 } else { INSPECT_MAX };
    if size > max {
        return Err(format!("The archive is {} MB, too big to look inside for a draft.", size >> 20));
    }
    // Never /tmp with a name another user can guess: they could make the folder first and swap the file.
    let state = state_dir();
    drop_old_looks(&state);
    let dir = private_dir(&state, "add-")?;
    let file = dir.join("archive");
    let f = file.to_string_lossy().to_string();
    eprintln!("Looking inside the archive ...");
    let got = cmd("curl")
        .args(["-fsSL", "-m", "300", "--max-filesize", &max.to_string(), "-o", &f, "--", url])
        .status()
        .is_ok_and(|s| s.success());
    let list = if got { list_archive(&f) } else { None };
    let _ = std::fs::remove_dir_all(&dir);
    archive_layout(&list.ok_or("Could not download or list the archive.")?, id, ver)
}

/// A list longer than this is no app's: a small archive can name millions of files.
const LIST_MAX: u64 = 32 << 20;

/// `tar -tv`, read only so far. None when tar cannot list it, or the list is too long.
fn list_archive(file: &str) -> Option<String> {
    use std::io::Read;
    use std::process::Stdio;
    let mut child = cmd("tar").args(["-tvf", file]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut said = vec![];
    let read = child.stdout.take()?.take(LIST_MAX + 1).read_to_end(&mut said);
    if read.is_err() || said.len() as u64 > LIST_MAX {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    }
    child.wait().ok()?.success().then(|| String::from_utf8_lossy(&said).into_owned())
}

/// From `tar -tv` output: (folder, program). Pure, for tests.
fn archive_layout(listing: &str, id: &str, ver: &str) -> Result<(String, String), String> {
    // "-rwxr-xr-x user/group 1234 2026-01-01 12:00 dir/rg": mode, then the name after five fields.
    let entries: Vec<(char, bool, String)> = listing
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            let mode = f.first()?;
            let name = f.get(5..)?.join(" ");
            let name = name.split(" -> ").next()?.trim_start_matches("./").trim_end_matches('/').to_string();
            (!name.is_empty()).then(|| (mode.chars().next().unwrap_or('?'), mode.chars().nth(3) == Some('x'), name))
        })
        .collect();
    if entries.is_empty() {
        return Err("The archive lists nothing.".into());
    }
    let top = |n: &str| n.split('/').next().unwrap_or("").to_string();
    let first = top(&entries[0].2);
    let one_folder = entries.iter().all(|e| top(&e.2) == first) && entries.iter().any(|e| e.2.contains('/'));
    let rel =
        |n: &str| if one_folder { n.split_once('/').map_or(String::new(), |x| x.1.to_string()) } else { n.to_string() };
    let progs: Vec<String> = entries
        .iter()
        .filter(|e| e.0 == '-' && e.1)
        .map(|e| rel(&e.2))
        .filter(|r| {
            !r.is_empty()
                && !r.contains(".so")
                && !r.ends_with(".sh")
                && !r.contains("chrome-sandbox")
                && !r.contains("crashpad")
        })
        .collect();
    let base = |p: &str| p.rsplit('/').next().unwrap_or(p).to_lowercase();
    let id_l = id.to_lowercase();
    let named: Vec<&String> = progs.iter().filter(|p| base(p) == id_l).collect();
    let exec = match (named.as_slice(), progs.as_slice()) {
        ([one], _) => (*one).clone(),
        (_, [one]) => one.clone(),
        _ => {
            let near: Vec<&String> =
                progs.iter().filter(|p| id_l.starts_with(&base(p)) || base(p).starts_with(&id_l)).collect();
            match near.as_slice() {
                [one] => (*one).clone(),
                _ => {
                    return Err(format!(
                        "Several programs in the archive: {}. Pick one for exec.",
                        progs.iter().take(6).cloned().collect::<Vec<_>>().join(", ")
                    ));
                }
            }
        }
    };
    let from = if one_folder {
        if !ver.is_empty() && first.contains(ver) { pattern(&first, ver) } else { first }
    } else {
        ".".to_string()
    };
    let safe = |s: &str| !s.chars().any(|c| c == '"' || c == '\\' || c.is_control());
    if !safe(&from) || !safe(&exec) {
        return Err("A name in the archive has quotes or control characters.".into());
    }
    Ok((from, exec))
}

#[cfg(test)]
mod tests {
    use super::super::testing::Tmp;
    use super::*;

    #[test]
    fn archive_layout_finds_folder_and_program() {
        let rg = "drwxr-xr-x a/a 0 2026-01-01 00:00 ripgrep-15.2.0-x86_64-unknown-linux-musl/\n\
    -rw-r--r-- a/a 10 2026-01-01 00:00 ripgrep-15.2.0-x86_64-unknown-linux-musl/README.md\n\
    -rwxr-xr-x a/a 9000 2026-01-01 00:00 ripgrep-15.2.0-x86_64-unknown-linux-musl/rg\n\
    -rw-r--r-- a/a 10 2026-01-01 00:00 ripgrep-15.2.0-x86_64-unknown-linux-musl/complete/rg.bash\n";
        assert_eq!(
            archive_layout(rg, "ripgrep", "15.2.0"),
            Ok(("ripgrep-{version}-x86_64-unknown-linux-musl".into(), "rg".into()))
        );
        // No folder of its own: everything is the app.
        let flat = "-rwxr-xr-x a/a 9 2026-01-01 00:00 ./tool\n-rw-r--r-- a/a 9 2026-01-01 00:00 ./LICENSE\n";
        assert_eq!(archive_layout(flat, "tool", "1.0"), Ok((".".into(), "tool".into())));
        // An Electron app: the one named like the app wins over its helpers.
        let el = "-rwxr-xr-x a/a 9 2026-01-01 00:00 App-x64/app\n-rwxr-xr-x a/a 9 2026-01-01 00:00 App-x64/chrome-sandbox\n\
    -rwxr-xr-x a/a 9 2026-01-01 00:00 App-x64/libffmpeg.so\n-rwxr-xr-x a/a 9 2026-01-01 00:00 App-x64/bin/other\n";
        assert_eq!(archive_layout(el, "app", "2.0"), Ok(("App-x64".into(), "app".into())));
        // Two programs, neither named like the app: stays FILL IN.
        let two = "-rwxr-xr-x a/a 9 2026-01-01 00:00 d/x\n-rwxr-xr-x a/a 9 2026-01-01 00:00 d/y\n";
        assert!(archive_layout(two, "zzz", "1").is_err());
    }

    #[test]
    fn only_old_looks_are_dropped() {
        let t = Tmp::new("looks");
        let (old, new, other) = ("add-00000000000000aa", "add-00000000000000bb", "add-mine");
        for d in [old, new, other] {
            std::fs::create_dir(t.0.join(d)).unwrap();
        }
        let ago = std::time::SystemTime::now() - std::time::Duration::from_secs(100_000);
        for d in [old, other] {
            std::fs::File::open(t.0.join(d)).unwrap().set_modified(ago).unwrap();
        }
        drop_old_looks(&t.0);
        assert!(!t.0.join(old).exists() && t.0.join(new).exists() && t.0.join(other).exists());
    }
}
