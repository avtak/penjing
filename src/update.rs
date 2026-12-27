//! `penjing update`: every source in turn. It asks what is new, leaves open apps alone, asks the user, installs, and says
//! how it ended.

use crate::{Args, care, config, heading, history, ids, plugin, print_result, selected};
use serde_json::{Value, json};

pub fn run(a: &Args) -> Result<bool, String> {
    // An agent (penjing mcp) updates only sources that are on, and never a manual one (firmware): those are the
    // user's to choose.
    if history::agent()
        && let Some(id) = &a.plugin
    {
        let p = plugin::find(id)?;
        if config::load()?.disabled.contains(id) {
            return Err(format!("{id} is switched off; only the user can update it"));
        }
        if p.manual {
            return Err(format!("{id} is installed only when the user asks (firmware); not by an agent"));
        }
        if p.kind != "packages" {
            return Err(format!("{id} is not an update source"));
        }
    }
    let mut ran = Ran::default();
    for p in selected(a, "update")? {
        if !update_source(a, &p, &mut ran)? {
            break;
        }
    }
    let Ran { failed, waiting, notes } = ran;
    if !a.no_summary {
        eprintln!("\n\x1b[1m== Done\x1b[0m");
    }
    for n in &notes {
        say!("-> {n}");
    }
    // Not a failure: nothing broke, and it is offered again. The window reads these lines (ui-cui-rs/src/answers.rs).
    for (name, why) in &waiting {
        say!("Waits: {name}: {why}");
    }
    if failed.is_empty() {
        if !a.no_summary {
            say!("{}", if waiting.is_empty() { "All steps OK." } else { "Everything else is OK." });
        }
        Ok(true)
    } else {
        say!("Failed: {}", failed.join(" "));
        Ok(false)
    }
}

/// What an update run has to say at its end.
#[derive(Default)]
struct Ran {
    failed: Vec<String>,
    /// What could not be updated now, by its name, and why: open, or its updater said "later".
    waiting: Vec<(String, String)>,
    notes: Vec<String>,
}

impl Ran {
    fn waits(&mut self, plugin: &str, id: &str, name: &str, why: &str) {
        history::note(format!("{plugin}: {id} waits: {why}"));
        self.waiting.push((name.to_string(), why.to_string()));
    }
}

/// The name the check gave this id, else the id.
fn name_of(checked: &Value, id: &str) -> String {
    let rows = checked["updates"].as_array().into_iter().flatten();
    let name = rows.filter(|r| r["id"] == id).find_map(|r| r["name"].as_str());
    name.filter(|n| !n.is_empty()).unwrap_or(id).to_string()
}

/// Updates one source: asks what is new, leaves open apps alone, asks the user, installs. False: a critical source
/// failed, and nothing else may change after it.
fn update_source(a: &Args, p: &plugin::Plugin, ran: &mut Ran) -> Result<bool, String> {
    heading(p);
    if p.manual && a.plugin.is_none() {
        match p.call("check", &[], a.yes) {
            Ok(v) => {
                print_result("check", &v);
                // Only when there is something to install: after "Up to date." the hint read as a contradiction.
                if v["updates"].as_array().is_some_and(|u| !u.is_empty()) {
                    say!("-> Only checked. Install with: penjing update -p {}", p.id);
                }
            }
            Err(e) => eprintln!("!! {}: check failed: {e}", p.id),
        }
        return Ok(true);
    }
    // Ask what is new first, so an app that is open can be left alone.
    let mut checked = Value::Null;
    let want: Vec<String> = if !a.rest.is_empty() {
        a.rest.clone()
    } else if p.answers("check") {
        match p.call("check", &[], a.yes) {
            Ok(v) => {
                print_result("check", &v);
                checked = v;
                ids(&checked["updates"])
            }
            Err(e) => {
                eprintln!("!! {}: check failed: {e}", p.id);
                ran.failed.push(p.id.clone());
                if p.critical {
                    eprintln!("!! {} is critical; stopping before anything else changes.", p.id);
                    return Ok(false);
                }
                return Ok(true);
            }
        }
    } else {
        vec![]
    };
    if p.answers("check") && want.is_empty() {
        return Ok(true); // print_result said "Up to date."
    }
    let mut go = want.clone();
    if p.answers("running") {
        go.retain(|id| match p.call("running", &[id.as_str()], a.yes) {
            Ok(v) if v["running"] == json!(true) => {
                let name = name_of(&checked, id);
                say!("-> {name} is open, skipped. Close it and run: penjing update -p {} {id}", p.id);
                ran.waits(&p.id, id, &name, "it is open. Close it, then update it again.");
                false
            }
            _ => true,
        });
        if go.is_empty() {
            return Ok(true);
        }
    }
    // Ask, as dnf did in update-all. -y is yes; with no terminal and no -y it is an error, not a yes.
    let question = if p.answers("check") {
        format!("Install {} update(s) from {}?", go.len(), p.name)
    } else {
        format!("Run the updaters of {}?", p.name) // no check: the count is unknown
    };
    if !care::confirm(&question, a.yes, true)? {
        say!("-> Skipped.");
        return Ok(true);
    }
    // Everything new: no names, so the plugin can do one transaction.
    let names: Vec<&str> =
        if a.rest.is_empty() && go.len() == want.len() { vec![] } else { go.iter().map(String::as_str).collect() };
    match p.call("update", &names, a.yes) {
        Ok(v) => {
            report_update(p, &v, &go, ran);
        }
        Err(e) => {
            eprintln!("!! {}: update failed: {e}", p.id);
            history::note(format!("{}: update failed: {e}", p.id));
            ran.failed.push(p.id.clone());
            if p.critical {
                eprintln!("!! {} is critical; stopping before anything else changes.", p.id);
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// One source's answer: what it updated, what failed, and what the user must read.
fn report_update(p: &plugin::Plugin, v: &Value, go: &[String], ran: &mut Ran) {
    let up: Vec<&str> = v["updated"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let none_done = ["failed", "waiting"].iter().any(|k| v[k].as_array().is_some_and(|f| !f.is_empty()));
    if !up.is_empty() {
        history::note(format!("{}: updated {}", p.id, up.join(", ")));
    } else if !none_done {
        // Some plugins do not list what they updated (flatpak, uv): what was asked for, then.
        history::note(format!(
            "{}: asked to update {}",
            p.id,
            if go.is_empty() { "everything waiting".into() } else { go.join(", ") }
        ));
    }
    for f in v["failed"].as_array().into_iter().flatten() {
        let id = f["id"].as_str().unwrap_or("?");
        eprintln!("!! {id}: {}", f["error"].as_str().unwrap_or(""));
        history::note(format!("{}: {id} failed: {}", p.id, f["error"].as_str().unwrap_or("")));
        ran.failed.push(format!("{}:{id}", p.id));
    }
    for w in v["waiting"].as_array().into_iter().flatten() {
        let id = w["id"].as_str().unwrap_or("?");
        ran.waits(&p.id, id, w["name"].as_str().unwrap_or(id), w["reason"].as_str().unwrap_or("not now"));
    }
    // Each note shows in its plugin's section. One that asks the user to act
    // (reboot, restart an app) is repeated at the end, where it is not missed.
    for n in v["notes"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        say!("-> {n}");
        if n.contains("Reboot") || n.contains("Restart") {
            ran.notes.push(n.to_string());
        }
    }
}
