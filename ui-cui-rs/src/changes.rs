//! What is new in this Penjing, from the CHANGELOG.md built into the window: the same text from every package
//! (COPR, apt, the AUR, a source build), with no network and no file to find. Preferences, About shows this version's
//! part; after Penjing updated itself, the Updates page says so once.

use crate::look;

const CHANGELOG: &str = include_str!("../../CHANGELOG.md");

/// The whole changelog, for "All changes".
pub const ALL: &str = "https://github.com/avtak/penjing/blob/main/CHANGELOG.md";

/// This window's version: the engine and the window are always released together.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// One line of the changelog: its bold start, if it has one, and the rest.
#[derive(Debug, PartialEq)]
pub struct Item {
    pub title: String,
    pub text: String,
}

/// What the changelog says for `version`; empty when it has no part for it.
pub fn of(version: &str) -> Vec<Item> {
    items(CHANGELOG, version)
}

/// Whether this Penjing is not the one that opened the window last time; the version is written down either way. The
/// first start only writes it down: the welcome is shown then.
pub fn new_since_last_start() -> bool {
    let seen = last_seen(look::seen_version(), look::welcomed());
    if seen.as_deref() != Some(VERSION) {
        let _ = look::save_seen_version(VERSION);
    }
    is_new(seen.as_deref(), VERSION) && !of(VERSION).is_empty()
}

/// The version that opened the window last time. None written down but the welcome seen: one before 0.3.12, which did
/// not write it down.
fn last_seen(saved: Option<String>, welcomed: bool) -> Option<String> {
    saved.or_else(|| welcomed.then(|| "before 0.3.12".to_string()))
}

/// Another version opened the window last time; none (the first start) is not new.
fn is_new(seen: Option<&str>, now: &str) -> bool {
    seen.is_some_and(|s| s.trim() != now)
}

fn items(text: &str, version: &str) -> Vec<Item> {
    let head = format!("## {version}");
    let mut lines: Vec<String> = Vec::new();
    let mut inside = false;
    for l in text.lines() {
        if l.starts_with("## ") {
            if inside {
                break;
            }
            inside = l.trim() == head;
        } else if !inside || l.trim().is_empty() {
        } else if let Some(rest) = l.strip_prefix("- ") {
            lines.push(rest.trim().to_string());
        } else if let Some(last) = lines.last_mut() {
            last.push(' ');
            last.push_str(l.trim());
        }
    }
    lines.iter().map(|l| item(l)).collect()
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

/// "**Bold start:** the rest" -> the two parts; Markdown a person does not need to see goes.
fn item(line: &str) -> Item {
    let plain = |s: &str| s.replace("**", "").replace('`', "").trim().to_string();
    match line.strip_prefix("**").and_then(|r| r.split_once("**")) {
        // "**It says why,** as Fedora does": on lines of their own, the title ends and the text starts anew.
        Some((title, rest)) => match plain(title).strip_suffix(',') {
            Some(t) => Item { title: format!("{t}."), text: capital(&plain(rest)) },
            None => Item { title: plain(title), text: plain(rest) },
        },
        None => Item { title: String::new(), text: plain(line) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = "# Changelog\n\n## Unreleased\n\n- Soon.\n\n## 0.3.11\n\n- **Get apps has AI tools:** ChatGPT,\n  \
                       Claude and `npm` packages.\n- One more, plain.\n\n## 0.3.10\n\n- Older.\n";

    #[test]
    fn a_versions_part_only_with_its_lines_joined() {
        let got = items(LOG, "0.3.11");
        assert_eq!(got.len(), 2);
        assert_eq!(
            got[0],
            Item { title: "Get apps has AI tools:".into(), text: "ChatGPT, Claude and npm packages.".into() }
        );
        assert_eq!(got[1], Item { title: String::new(), text: "One more, plain.".into() });
        assert_eq!(items(LOG, "0.3.10").len(), 1);
        assert!(items(LOG, "0.3.1").is_empty(), "no prefix match");
        assert!(items(LOG, "9.9.9").is_empty());
    }

    #[test]
    fn a_title_that_runs_on_ends_before_its_text() {
        let got = item("**It says why an update waits,** as Fedora does.");
        assert_eq!(got, Item { title: "It says why an update waits.".into(), text: "As Fedora does.".into() });
    }

    #[test]
    fn only_another_version_is_new() {
        assert!(is_new(Some("0.3.10"), "0.3.11"));
        assert!(!is_new(Some("0.3.11"), "0.3.11") && !is_new(Some(" 0.3.11 "), "0.3.11"));
        assert!(!is_new(None, "0.3.11"), "the first start shows the welcome instead");
    }

    #[test]
    fn a_window_used_before_without_a_version_was_an_older_one() {
        assert!(is_new(last_seen(None, true).as_deref(), "0.3.12"), "0.3.11 wrote no version");
        assert!(!is_new(last_seen(None, false).as_deref(), "0.3.12"), "a first start");
        assert!(!is_new(last_seen(Some("0.3.12".into()), true).as_deref(), "0.3.12"));
    }

    #[test]
    fn the_built_in_changelog_reads() {
        let got = of("0.3.11");
        assert!(got.len() >= 2 && got.iter().all(|i| !i.text.is_empty() && !i.text.contains("**")));
    }
}
