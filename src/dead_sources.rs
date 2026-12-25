//! `penjing repo ...`, and the sources that are gone: a package repository the user added whose server says "not
//! found". The system plugin finds them during a check (plugins/system/dead_sources.py); here they are said in words,
//! and switched off or on again in the package manager's own settings, with the password dialog.

use crate::{plugin, repos, users_own};
use serde_json::Value;

/// `penjing repo list | add ID | remove ID | off ID | on ID`.
pub fn repo(rest: &[String], json: bool, yes: bool) -> Result<bool, String> {
    match rest.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["list"] => repos::list(json),
        ["add", id] => {
            users_own("adding a repository")?;
            repos::add(id, yes)
        }
        ["remove", id] => {
            users_own("taking a repository out")?;
            repos::remove(id)
        }
        ["off", id] => switch(id, false),
        ["on", id] => switch(id, true),
        _ => Err("repo list [--json] | repo add ID [-y] | repo remove ID | repo off ID | repo on ID".into()),
    }
}

/// Any repository of the system by its id, as dnf lists it. Off, it is not asked any more; its file and what came from
/// it stay.
fn switch(id: &str, on: bool) -> Result<bool, String> {
    users_own("switching a repository on or off")?;
    if !plain_id(id) {
        return Err(format!("not a repository id: {id}"));
    }
    plugin::find("system")?.call(if on { "source-on" } else { "source-off" }, &[id], true)?;
    if on {
        println!("{id} is on again.");
    } else {
        println!("{id} is off. What came from it stays installed. On again: penjing repo on {id}");
    }
    Ok(true)
}

/// What dnf allows in an id (a COPR one is `copr:HOST:OWNER:PROJECT`), and never an option.
fn plain_id(id: &str) -> bool {
    !id.is_empty() && !id.starts_with('-') && id.chars().all(|c| c.is_ascii_alphanumeric() || "-_.:@+".contains(c))
}

/// One line for each source that is gone, for `penjing check`.
pub fn lines(v: &Value) -> Vec<String> {
    let text = |s: &Value, k: &str| s[k].as_str().unwrap_or("?").to_string();
    v["sources"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| {
            let from: Vec<&str> = s["packages"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            let what = match from[..] {
                [] => String::new(),
                [one] => format!(". {one} stays, but gets no updates from it"),
                [first, ..] => format!(". {first} and {} more stay, but get no updates from it", from.len() - 1),
            };
            let off = if s["off"] == Value::Bool(true) {
                format!(". To switch it off: penjing repo off {}", text(s, "id"))
            } else {
                String::new()
            };
            format!("A source is gone: {}: {}{what}{off}", text(s, "name"), text(s, "reason"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_source_that_is_gone_is_said_in_words() {
        let one = json!({"id": "copr:h:zeno:scrcpy", "name": "Copr repo for scrcpy", "reason": "COPR has no project zeno/scrcpy any more",
                         "packages": ["scrcpy"], "off": true});
        assert_eq!(
            lines(&json!({"sources": [one]})),
            [
                "A source is gone: Copr repo for scrcpy: COPR has no project zeno/scrcpy any more. scrcpy stays, but gets \
              no updates from it. To switch it off: penjing repo off copr:h:zeno:scrcpy"
            ]
        );
        let many =
            json!({"sources": [{"id": "x", "name": "X", "reason": "r", "packages": ["a", "b", "c"], "off": false}]});
        assert_eq!(lines(&many), ["A source is gone: X: r. a and 2 more stay, but get no updates from it"]);
        assert!(lines(&json!({"updates": []})).is_empty());
    }

    #[test]
    fn ids_are_plain() {
        assert!(plain_id("copr:copr.fedorainfracloud.org:zeno:scrcpy") && plain_id("copr:h:@group:x"));
        assert!(!plain_id("-y") && !plain_id("a b") && !plain_id("") && !plain_id("a;b") && !plain_id("*"));
    }
}
