//! `penjing projects`: the projects under home and the environments they use; `projects git`, the state of their git
//! repositories; and `projects fetch`, which asks their servers what is new. Penjing never pulls, pushes or commits.

use crate::care::{active, human, out};
use crate::plugin::Plugin;
use crate::users_own;
use serde_json::{Value, json};

pub fn run(rest: &[String], json: bool) -> Result<bool, String> {
    match rest.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => map(json),
        ["git"] => git(json),
        ["fetch", ref paths @ ..] => {
            users_own("asking the servers of your repositories")?;
            fetch(paths, json)
        }
        _ => Err("projects [--json] | projects git [--json] | projects fetch [PATH...] [--json]".into()),
    }
}

fn plugin(sub: &str) -> Result<Plugin, String> {
    active(sub, None)?.into_iter().find(|p| p.id == "projects").ok_or_else(|| "No plugin maps projects here.".into())
}

/// The projects plugin's read-only map. "No link found" is not "unused".
fn map(as_json: bool) -> Result<bool, String> {
    let v = plugin("map")?.call("map", &[], false)?;
    if as_json {
        out(v.to_string());
        return Ok(true);
    }
    let empty = vec![];
    let projects = v["projects"].as_array().unwrap_or(&empty);
    out(format!("{} projects, looked at in {} s:", projects.len(), v["seconds"]));
    for pr in projects {
        out(format!("\n  \x1b[1m{}\x1b[0m  {}", pr["name"].as_str().unwrap_or(""), pr["path"].as_str().unwrap_or("")));
        for e in pr["envs"].as_array().into_iter().flatten() {
            let size = e["bytes"].as_u64().map(|b| format!("  {}", human(b))).unwrap_or_default();
            out(format!("    {}{size}", e["label"].as_str().unwrap_or("")));
        }
    }
    out("\nEnvironments:".into());
    for e in v["environments"].as_array().unwrap_or(&empty) {
        let by = e["used_by"].as_array().map_or(0, Vec::len) + e["users"].as_array().map_or(0, Vec::len);
        let who = if by == 0 { "no link found".to_string() } else { format!("{by} user(s)") };
        let def = if e["default"] == json!(true) { ", the default" } else { "" };
        out(format!("  {:<36} {who}{def}", e["label"].as_str().unwrap_or("")));
    }
    out("\n\"No link found\" is not \"unused\": Penjing reads project files, not what runs.".into());
    Ok(true)
}

/// What one repository needs, in words: "2 commits to push, 3 changed files". Nothing: it is even with its server.
fn needs(r: &Value) -> Vec<String> {
    let n = |k: &str| r[k].as_u64().unwrap_or(0);
    let some = |k: &str, one: &str, more: &str| match n(k) {
        0 => None,
        1 => Some(format!("1 {one}")),
        x => Some(format!("{x} {more}")),
    };
    if let Some(e) = r["error"].as_str() {
        return vec![format!("could not be read: {e}")];
    }
    if r["remote"].is_null() {
        let mut v = vec!["only on this computer".to_string()];
        v.extend(some("changed", "changed file", "changed files"));
        return v;
    }
    [
        some("conflicts", "conflict", "conflicts"),
        some("ahead", "commit to push", "commits to push"),
        some("behind", "commit behind", "commits behind"),
        some("changed", "changed file", "changed files"),
        some("new", "new file or folder", "new files or folders"),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn git(as_json: bool) -> Result<bool, String> {
    let v = plugin("repos")?.call("repos", &[], false)?;
    if as_json {
        out(v.to_string());
        return Ok(true);
    }
    let all = v["repos"].as_array().map(Vec::as_slice).unwrap_or_default();
    let mut even = 0;
    for r in all {
        let what = needs(r);
        if what.is_empty() {
            even += 1;
            continue;
        }
        out(format!(
            "  {:<44} {:<20} {}",
            r["path"].as_str().unwrap_or(""),
            r["branch"].as_str().unwrap_or("(no branch)"),
            what.join(", ")
        ));
    }
    out(format!(
        "{even} of {} are even with their server, as far as git last heard. Ask again: penjing projects fetch",
        all.len()
    ));
    Ok(true)
}

fn fetch(paths: &[&str], as_json: bool) -> Result<bool, String> {
    eprintln!("-> Asking the servers. No file, branch or commit of yours changes.");
    let v = plugin("fetch")?.call("fetch", paths, false)?;
    let failed = v["failed"].as_array().map(Vec::as_slice).unwrap_or_default();
    if as_json {
        out(v.to_string());
        return Ok(failed.is_empty());
    }
    for f in failed {
        eprintln!("!! {}: {}", f["path"].as_str().unwrap_or("?"), f["error"].as_str().unwrap_or("?"));
    }
    // The last line is what the window's message says.
    let ok = v["fetched"].as_array().map_or(0, Vec::len);
    match (ok, failed) {
        (1, []) => println!("Asked its server."),
        (0, [one]) => println!("{}", one["error"].as_str().unwrap_or("It could not be asked.")),
        (n, []) => println!("Asked the servers of {n} projects."),
        (n, f) => println!("Asked the servers of {n} projects. {} did not answer or need you.", f.len()),
    }
    Ok(failed.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repository_says_what_it_needs() {
        let r = |v: Value| needs(&v).join(", ");
        assert_eq!(
            r(json!({"remote": "origin", "ahead": 2, "behind": 1, "changed": 1, "new": 0})),
            "2 commits to push, 1 commit behind, 1 changed file"
        );
        assert_eq!(r(json!({"remote": "origin", "ahead": 0, "behind": null, "changed": 0, "new": 0})), "");
        assert_eq!(r(json!({"remote": null, "changed": 3})), "only on this computer, 3 changed files");
        assert_eq!(r(json!({"error": "bad config"})), "could not be read: bad config");
    }
}
