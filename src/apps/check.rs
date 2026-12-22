//! Is there an update, and may it be installed?

use super::back::left;
use super::exec::state_dir;
use super::manifest::Manifest;
use super::presence::{installed, updater_check, updater_version};
use super::sources::newest;
use super::version::order;
use serde_json::{Value, json};

fn row(m: &Manifest, have: Option<String>, want: &str) -> Value {
    json!({"id": m.id, "name": m.name, "installed": have, "available": want})
}

pub(super) fn check_one(m: &Manifest) -> Result<Option<Value>, String> {
    if m.install.kind == "updater" {
        let (have, want, avail) = updater_check(m.source.updater.as_deref().ok_or("no source.updater")?)?;
        return Ok(avail.then(|| row(m, Some(updater_version(m, have)), want.as_deref().unwrap_or("?"))));
    }
    if m.source.format.as_deref() == Some("manual") {
        return Ok(None); // no update source known: listed, never checked
    }
    let have = installed(m);
    if have.is_none() && m.install.kind != "appimage" {
        return Ok(None); // not installed here: nothing to update
    }
    // "+" is semver build metadata: a local build (0.4.0+local). Never replace it with a release.
    if let Some(h) = have.as_deref().filter(|h| h.contains('+')) {
        eprintln!("github-release: {} is a local build ({h}), skipped.", m.name);
        return Ok(None);
    }
    let r = newest(m)?;
    let Some(h) = have.as_deref() else { return Ok(Some(row(m, None, &r.tag))) };
    Ok(match order(&r.tag, h) {
        // The user went back from this very version: shown, so they can take it again, never put back by itself.
        Some(std::cmp::Ordering::Greater) if went_back(&r.tag, left(m, &state_dir()).as_deref()) => {
            let mut v = row(m, have, &format!("{} (you went back from it)", r.tag));
            v["unsure"] = json!(true);
            v["left"] = json!(true);
            Some(v)
        }
        Some(std::cmp::Ordering::Greater) => Some(row(m, have, &r.tag)),
        Some(_) => None,
        // Not known to be newer: shown, so the user can look, but "Update all" leaves it alone ("unsure").
        None => {
            let mut v = row(m, have, &format!("{} (different version, check)", r.tag));
            v["unsure"] = json!(true);
            Some(v)
        }
    })
}

fn went_back(tag: &str, left: Option<&str>) -> bool {
    left.is_some_and(|l| order(tag, l) == Some(std::cmp::Ordering::Equal))
}

/// A `check` row "Update all" installs: not one whose version order is unknown, nor one the user went back from.
pub(super) fn sure(row: &Value) -> bool {
    row["unsure"] != json!(true)
}

/// Whether an update asked for by name may run. Nobody's local build is replaced and nobody is put on an older
/// version. The user may also install it for the first time, or take a version whose order is unknown; an agent gets
/// only what `check` lists as a sure update (review 20.12.2026: naming an app got an agent around all of that).
pub(super) fn may_update(m: &Manifest, agent: bool) -> Result<(), String> {
    if agent {
        return match check_one(m)? {
            Some(r) if installed(m).is_none() && m.install.kind != "updater" => Err(format!(
                "{} is not installed; installing it ({}) is the user's to do",
                m.name,
                r["available"].as_str().unwrap_or("?")
            )),
            Some(r) if sure(&r) => Ok(()),
            Some(r) if r["left"] == json!(true) => Err(format!(
                "the user went back from this version of {}, so taking it again is theirs to choose",
                m.name
            )),
            Some(_) => Err(format!(
                "{}: Penjing cannot tell whether the version offered is newer, so this update is the user's to choose",
                m.name
            )),
            None => Err(format!("no update is waiting for {}", m.name)),
        };
    }
    let Some(have) = installed(m).filter(|_| m.install.kind != "updater") else { return Ok(()) };
    if have.contains('+') {
        return Err(format!("{} is a local build ({have}); Penjing does not replace it with a release", m.name));
    }
    let r = newest(m)?;
    if order(&r.tag, &have) == Some(std::cmp::Ordering::Less) {
        return Err(format!(
            "{} is on {have}, which is newer than {} from its source; nothing was changed",
            m.name, r.tag
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_version_the_user_left_is_held_back() {
        assert!(went_back("v2.0", Some("2.0")));
        assert!(!went_back("v2.1", Some("2.0")), "a newer one is offered again");
        assert!(!went_back("v2.0", None));
    }
}
