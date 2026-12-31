//! The plugin's subcommands (PLUGINS.md): list, check, running, update.

use super::check::{check_one, may_update, sure};
use super::exec::state_dir;
use super::install::{Stopped, mend_menu_entries, update_one};
use super::manifest::{Manifest, catalogue, covers, manifests};
use super::presence::{installed, running, updater_check, updater_version};
use serde_json::json;

/// Entry point: prints one JSON object, as every plugin does. Returns the exit code.
pub fn main(args: &[String]) -> i32 {
    let ms = manifests();
    let sub = args.first().map_or("", String::as_str);
    let ids: Vec<&str> = args.iter().skip(1).map(String::as_str).collect();
    // Named by the user (a setup restore): also an app penjing knows but that is not on this machine yet. Such an app
    // is in no other list, and an agent never installs one.
    let known: Vec<Manifest> =
        if sub == "update" && !crate::history::agent() && ids.iter().any(|i| !ms.iter().any(|m| m.id == *i)) {
            catalogue().into_iter().filter_map(|(_, t)| Manifest::read(&t).ok()).collect()
        } else {
            vec![]
        };
    let pick = |id: &str| ms.iter().chain(&known).find(|m| m.id == id);
    let out = match sub {
        "list" => json!({"items": ms.iter().map(|m| {
            let v = if m.install.kind == "updater" {
                Some(updater_version(m, m.source.updater.as_deref().and_then(|u| updater_check(u).ok()).and_then(|c| c.0)))
            } else {
                installed(m)
            };
            json!({"id": m.id, "name": m.name, "version": v, "covers": covers(m)})
        }).collect::<Vec<_>>()}),
        "check" => {
            let mut rows = vec![];
            let mut errors = vec![];
            let mut answered = vec![];
            for m in &ms {
                let found = check_one(m);
                if found.is_ok() {
                    answered.push(m);
                }
                match found {
                    Ok(Some(r)) => rows.push(r),
                    Ok(None) => {}
                    Err(e) => {
                        eprintln!("github-release: {}: {e}", m.id);
                        errors.push(json!({"id": m.id, "name": m.name, "error": e}));
                    }
                }
            }
            // Only the user's own check, and only apps whose project just answered: offline, "it has no logo" would be kept.
            let quiet = std::env::var("PENJING_NO_PROMPT").is_ok_and(|v| v == "1");
            let state = state_dir();
            if !quiet && !crate::history::agent() && std::fs::create_dir_all(&state).is_ok() {
                mend_menu_entries(answered, &state);
            }
            // A feed that cannot be read is said, never shown as up to date (Claude Desktop, 12.2026).
            json!({"updates": rows, "errors": errors})
        }
        "running" => json!({"running": ids.first().and_then(|i| pick(i)).is_some_and(running)}),
        "update" => {
            let state = state_dir();
            if let Err(e) = std::fs::create_dir_all(&state) {
                eprintln!("github-release: cannot make {}: {e}", state.display());
                return 1;
            }
            let (mut done, mut failed, mut waiting, mut notes) = (vec![], vec![], vec![], vec![]);
            let agent = crate::history::agent();
            let todo: Vec<&Manifest> = if ids.is_empty() {
                let mut go = vec![];
                for m in &ms {
                    match check_one(m) {
                        // An app the user added but never installed is in the list of updates (its first install). That
                        // is the user's click: for an agent "everything" is what is installed (review 20.12.2026).
                        Ok(Some(r)) if sure(&r) && agent && r["installed"].is_null() => {
                            notes.push(format!("{} is not installed yet; installing it is the user's to do.", m.name));
                        }
                        Ok(Some(r)) if sure(&r) => go.push(m),
                        _ => {}
                    }
                }
                go
            } else {
                ids.iter().filter_map(|i| pick(i)).collect()
            };
            mend_menu_entries(&ms, &state);
            for m in todo {
                if running(m) {
                    failed.push(json!({"id": m.id, "error": format!("{} is open. Close it first.", m.name)}));
                    continue;
                }
                // Named by someone: what `check` would have left alone is still left alone.
                if !ids.is_empty()
                    && let Err(e) = may_update(m, agent)
                {
                    failed.push(json!({"id": m.id, "error": e}));
                    continue;
                }
                eprintln!("-> {}", m.name);
                match update_one(m, &state) {
                    Ok(n) => {
                        done.push(m.id.clone());
                        notes.push(n);
                    }
                    Err(Stopped::Later(why)) => waiting.push(json!({"id": m.id, "name": m.name, "reason": why})),
                    Err(Stopped::Failed(e)) => failed.push(json!({"id": m.id, "error": e})),
                }
            }
            for i in ids.iter().filter(|i| pick(i).is_none()) {
                failed.push(json!({"id": i, "error": "no manifest with this id"}));
            }
            json!({"updated": done, "failed": failed, "waiting": waiting, "notes": notes})
        }
        _ => {
            eprintln!("github-release: unknown subcommand {sub}");
            return 2;
        }
    };
    println!("{out}");
    0
}
