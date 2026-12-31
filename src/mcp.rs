//! `penjing mcp`: penjing as an MCP server (Model Context Protocol, stdio transport: one JSON-RPC message per
//! line), so an agent such as Claude Code can read what penjing knows and ask it for changes:
//!
//!     claude mcp add penjing -- penjing mcp
//!
//! Reading tools say so (`readOnlyHint`), so a client may run them without asking. Change tools carry
//! `readOnlyHint: false` (and `destructiveHint` where something goes), so the client asks the user before each
//! call; root jobs still show the polkit dialog unless the user turned it off. Some things are never offered to an
//! agent, because an agent can be talked into them by what it reads: anything that cannot be undone (items marked
//! permanent: the Trash, worktrees), adding or removing repositories, installing tools or apps, restoring a setup,
//! moving files to the Trash, and the password setting itself. Those stay in the window and the command line.
//! `suggest_app` is the one way an agent touches installing: it puts a link on the user's suggestions list
//! (suggest.rs); installing it is the user's, in the window.
//!
//! Each tool runs this same penjing binary with `PENJING_CALLER=agent`, so every change lands in the history
//! (history.rs) as "agent". This server is the gate: the mark is an environment value the caller sets, so an agent
//! with a shell runs penjing unmarked, as the user (docs/MCP.md says so).

use serde_json::{Value, json};
use std::io::{BufRead, Read, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const PROTOCOL: &str = "2025-06-18";
/// Versions this server speaks; a client asking for another gets PROTOCOL and decides.
const SUPPORTED: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

struct Tool {
    name: &'static str,
    description: &'static str,
    /// JSON Schema of the arguments.
    input: fn() -> Value,
    read_only: bool,
    destructive: bool,
}

fn no_args() -> Value {
    json!({"type": "object", "properties": {}, "additionalProperties": false})
}

#[expect(clippy::too_many_lines, reason = "a table: one entry for each tool")]
fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "check_updates",
            description: "What updates are waiting, per source (system packages, Flatpak, Snap, developer tools, apps from GitHub and vendor feeds, firmware), with installed and newest versions. `held`: newer versions that cannot be installed yet, with the reason and what the user can do. `unsure` or `left` on an update: its order is unknown, or the user went back from it, so taking it is theirs to choose. `sources`: package sources that are gone, so what came from them gets no updates any more; the user can switch them off on the Updates page.",
            input: no_args,
            read_only: true,
            destructive: false,
        },
        Tool {
            name: "list_cleanup",
            description: "What Cleanup would remove and how much it frees, per item, with its id. Items marked permanent cannot be cleaned through this server.",
            input: no_args,
            read_only: true,
            destructive: false,
        },
        Tool {
            name: "care_status",
            description: "Power mode, battery charge limit, memory per app (with ids for stop_app), apps and background jobs at startup.",
            input: no_args,
            read_only: true,
            destructive: false,
        },
        Tool {
            name: "list_sources",
            description: "Every update source: on, off or not usable here and why, its tool and version, where its updates come from.",
            input: no_args,
            read_only: true,
            destructive: false,
        },
        Tool {
            name: "coverage",
            description: "Installs no source updates (apps from a file, AppImages, programs in ~/.local/bin), and Python environments left on an old Python.",
            input: no_args,
            read_only: true,
            destructive: false,
        },
        Tool {
            name: "repositories",
            description: "Vendors with an official signed repository that Penjing knows, and which are set up here.",
            input: no_args,
            read_only: true,
            destructive: false,
        },
        Tool {
            name: "big_files",
            description: "Big files, duplicates, and downloads and screenshots older than 30 days in the home folder (hidden folders left out). Old is not the same as unneeded: only the user knows. Can take a minute.",
            input: no_args,
            read_only: true,
            destructive: false,
        },
        Tool {
            name: "app_data",
            description: "What hidden folders (app data and caches) hold, per app.",
            input: no_args,
            read_only: true,
            destructive: false,
        },
        Tool {
            name: "projects",
            description: "The user's projects and the environments each uses (Python, Node, Rust, Conda, container images), and what uses each environment. Reads files only; no link found is not the same as unused.",
            input: no_args,
            read_only: true,
            destructive: false,
        },
        Tool {
            name: "list_apps",
            description: "The apps installed here that have a launcher (system packages, Flatpak, Snap, AppImages, apps Penjing installs): id, name, source, package or app ID, size, icon file, and `back`: the version an app can go back to. Reading only: uninstalling and going back are the user's, in Penjing's Apps.",
            input: no_args,
            read_only: true,
            destructive: false,
        },
        Tool {
            name: "app_catalogue",
            description: "The apps in Penjing's Get apps list, by kind: each published for Linux by its own maker (a signed repository, or verified on Flathub), with what it is, who makes it, whether it is open source, whether it is installed already, and why not when it cannot be installed here. Look here first when the user wants an app. Reading only: the user installs one in Penjing under Apps, Get apps. For an app that is not in it, use suggest_app.",
            input: no_args,
            read_only: true,
            destructive: false,
        },
        Tool {
            name: "health_checks",
            description: "Read-only checks: failed services, disk wear, battery health, boot time, filesystem errors (health); backup tools, and what exists on this computer only (backup).",
            input: no_args,
            read_only: true,
            destructive: false,
        },
        Tool {
            name: "uninstall_preview",
            description: "What removing an app would take with it (id from list_apps): the packages, and the files it leaves behind. Or why it is refused. Reading only: uninstalling is the user's, in Penjing's Apps.",
            input: || json!({"type": "object", "properties": {"id": {"type": "string", "description": "an app id from list_apps, e.g. system:btop"}}, "required": ["id"], "additionalProperties": false}),
            read_only: true,
            destructive: false,
        },
        Tool {
            name: "doctor",
            description: "What a bug report needs: system, desktop, tools, sources, recent failures. Names no user, host or home folder.",
            input: no_args,
            read_only: true,
            destructive: false,
        },
        Tool {
            name: "history",
            description: "The last changes Penjing made: when, who asked (window, command line, agent), the command, how it ended.",
            input: || json!({"type": "object", "properties": {"count": {"type": "integer", "minimum": 1, "maximum": 500, "description": "how many, newest first (default 50)"}}, "additionalProperties": false}),
            read_only: true,
            destructive: false,
        },
        Tool {
            name: "update",
            description: "Install waiting updates: all of them, one source, or named items of one source (ids from check_updates). Not a source the user switched off, and not firmware or what this computer builds itself (lpf): those are the user's. Root steps show the password dialog to the user. Apps that are open are skipped.",
            input: || {
                json!({"type": "object", "properties": {
                "source": {"type": "string", "description": "a source id from check_updates (e.g. flatpak); omit for every source"},
                "items": {"type": "array", "items": {"type": "string"}, "description": "item ids of that source; needs source"}},
                "additionalProperties": false})
            },
            read_only: false,
            destructive: false,
        },
        Tool {
            name: "clean",
            description: "Clean the named Cleanup items (ids from list_cleanup). Only items marked permanent: false and not default: false; the rest (the Trash, unused packages, old kernels, worktrees) are the user's, in the window.",
            input: || json!({"type": "object", "properties": {"items": {"type": "array", "items": {"type": "string"}, "minItems": 1}}, "required": ["items"], "additionalProperties": false}),
            read_only: false,
            destructive: true,
        },
        Tool {
            name: "set",
            description: "Change a care setting: the power profile (e.g. profile power-saver), the battery charge limit (charge-limit 80), an app or job at startup (app:<file>.desktop on|off, job:<unit> on|off). Not the password setting, nor the waiting period for new versions.",
            input: || json!({"type": "object", "properties": {"setting": {"type": "string"}, "value": {"type": "string"}}, "required": ["setting", "value"], "additionalProperties": false}),
            read_only: false,
            destructive: false,
        },
        Tool {
            name: "stop_app",
            description: "Stop a running app from the memory list (id from care_status, e.g. app:Google Chrome). Unsaved work in it is lost.",
            input: || json!({"type": "object", "properties": {"id": {"type": "string"}}, "required": ["id"], "additionalProperties": false}),
            read_only: false,
            destructive: true,
        },
        Tool {
            name: "suggest_app",
            description: "Suggest an app to the user, by its link: its GitHub page or its download page (https, a public web address). Penjing looks at the link itself, works out where the app's updates would come from, and shows it in Penjing's Apps as suggested by you, with the link and who publishes it. The user decides there whether to install it. This tool installs nothing. It refuses a flathub.org link: give that link to the user, who adds it with the + on Penjing's Updates page. Give only the link: the user sees what Penjing found, not your description.",
            input: || json!({"type": "object", "properties": {"link": {"type": "string", "description": "https://github.com/owner/app, or the app's download page"}}, "required": ["link"], "additionalProperties": false}),
            read_only: false,
            destructive: false,
        },
        Tool {
            name: "set_source",
            description: "Switch an update source off (id from list_sources). A source that is off is never checked or updated. Switching one back on is the user's, in Penjing's Preferences. Not care plugins, not the system's own packages.",
            input: || json!({"type": "object", "properties": {"id": {"type": "string"}, "on": {"type": "boolean"}}, "required": ["id", "on"], "additionalProperties": false}),
            read_only: false,
            destructive: false,
        },
    ]
}

/// An argument penjing gets as one word: never an option, never empty, no control characters.
fn plain(s: &str) -> Result<&str, String> {
    if s.is_empty() || s.starts_with('-') || s.chars().any(char::is_control) || s.len() > 512 {
        return Err(format!("not a valid id or value: {s:?}"));
    }
    Ok(s)
}

fn strings(v: &Value, key: &str) -> Result<Vec<String>, String> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(vec![]),
        Some(Value::Array(a)) => {
            a.iter().map(|x| x.as_str().map(str::to_string).ok_or(format!("{key} must be strings"))).collect()
        }
        _ => Err(format!("{key} must be a list of strings")),
    }
}

fn string(v: &Value, key: &str) -> Result<String, String> {
    v.get(key).and_then(Value::as_str).map(str::to_string).ok_or(format!("{key} is required"))
}

/// How long a tool may run before it is stopped, so a stuck call cannot hang the MCP server. None for the changes
/// (update, clean, stop, a setting): stopping one halfway, while a package manager works, could leave the system
/// worse than either finishing or never starting.
fn limit(name: &str) -> Option<Duration> {
    match name {
        "suggest_app" => Some(Duration::from_secs(200)), // the engine stops itself after 180 s
        "update" | "clean" | "set" | "stop_app" | "set_source" => None,
        _ => Some(Duration::from_secs(600)), // reading: big_files and app_data may take minutes
    }
}

/// Runs this penjing with `args` as the agent; (exit ok, stdout, stderr).
fn penjing(args: &[String], limit: Option<Duration>) -> Result<(bool, String, String), String> {
    let exe = crate::paths::self_exe()
        .ok_or("cannot find the penjing program: reinstall it, then restart this MCP server")?;
    let mut c = Command::new(exe);
    c.args(args).env("PENJING_CALLER", "agent");
    run_limited(c, limit)
}

/// Runs `c` with no stdin and its output read; past `limit` it is killed and the answer says so.
fn run_limited(mut c: Command, limit: Option<Duration>) -> Result<(bool, String, String), String> {
    let mut child = c
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot run penjing: {e}"))?;
    let read = |p: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut b = Vec::new();
            if let Some(mut p) = p {
                let _ = p.read_to_end(&mut b);
            }
            b
        })
    };
    let out = read(child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let err = read(child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let start = Instant::now();
    let status = loop {
        if let Some(st) = child.try_wait().map_err(|e| e.to_string())? {
            break st;
        }
        if let Some(l) = limit
            && start.elapsed() > l
        {
            let _ = child.kill();
            let _ = child.wait();
            // The readers are left: a program it started may still hold the output open.
            return Err(format!(
                "Penjing did not answer within {} seconds, so this call was stopped. Nothing else was changed by stopping it.",
                l.as_secs()
            ));
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let text =
        |t: std::thread::JoinHandle<Vec<u8>>| String::from_utf8_lossy(&t.join().unwrap_or_default()).into_owned();
    Ok((status.success(), text(out), text(err)))
}

fn args_of(a: &[&str]) -> Vec<String> {
    a.iter().map(std::string::ToString::to_string).collect()
}

/// What a tool call runs, after its checks: the penjing command line.
fn command_for(name: &str, a: &Value) -> Result<Vec<String>, String> {
    Ok(match name {
        "check_updates" => args_of(&["check", "--json"]),
        "list_cleanup" => args_of(&["clean", "--dry-run", "--json"]),
        "care_status" => args_of(&["care", "--json"]),
        "list_sources" => args_of(&["plugins", "--json"]),
        "coverage" => args_of(&["coverage", "--json"]),
        "repositories" => args_of(&["repo", "list", "--json"]),
        "big_files" => args_of(&["files", "--json"]),
        "app_data" => args_of(&["appdata", "--json"]),
        "projects" => args_of(&["projects", "--json"]),
        "list_apps" => args_of(&["apps", "--json"]),
        "app_catalogue" => args_of(&["get", "--json"]),
        "health_checks" => args_of(&["checks", "--json"]),
        "uninstall_preview" => {
            vec!["uninstall".into(), plain(&string(a, "id")?)?.into(), "--dry-run".into(), "--json".into()]
        }
        "doctor" => args_of(&["doctor"]),
        "history" => {
            let n = a.get("count").and_then(Value::as_u64).unwrap_or(50).clamp(1, 500);
            vec!["history".into(), n.to_string(), "--json".into()]
        }
        "update" => {
            let mut c = args_of(&["update", "-y", "--no-summary"]);
            let items = strings(a, "items")?;
            match a.get("source").and_then(Value::as_str) {
                Some(s) => {
                    c.extend(["-p".to_string(), plain(s)?.to_string()]);
                    for i in &items {
                        c.push(plain(i)?.to_string());
                    }
                }
                None if !items.is_empty() => return Err("items need a source".into()),
                None => {}
            }
            c
        }
        "clean" => {
            let items = strings(a, "items")?;
            if items.is_empty() {
                return Err("name the items to clean (ids from list_cleanup)".into());
            }
            // What each item is now: a permanent one (the Trash, a worktree) is the user's to do, in the window.
            let (ok, out, err) = penjing(&args_of(&["clean", "--dry-run", "--json"]), limit("list_cleanup"))?;
            let list: Value =
                serde_json::from_str(&out).map_err(|_| format!("could not read the cleanup list: {}", err.trim()))?;
            let all = list["items"].as_array().cloned().unwrap_or_default();
            // The same rule the engine enforces (care.rs): only items that can be had again and are ticked by default.
            for i in &items {
                plain(i)?;
                let it = all.iter().find(|x| x["id"] == json!(i)).ok_or(format!("{i}: not in the cleanup list now"))?;
                if it["permanent"] != json!(false) || it["default"] == json!(false) {
                    return Err(format!(
                        "{i} is the user's to clean, in Penjing's Cleanup (it cannot be undone, or it is never ticked by default)"
                    ));
                }
            }
            if !ok && all.is_empty() {
                return Err(format!("the cleanup list failed: {}", err.trim()));
            }
            let mut c = args_of(&["clean", "-y"]);
            c.extend(items);
            c
        }
        "set" => {
            let (s, v) = (string(a, "setting")?, string(a, "value")?);
            // The password, and the waiting period that keeps a bad release away.
            if s == "password" || s == "wait" {
                return Err(format!("the {s} setting is the user's to change, in Penjing's Preferences"));
            }
            vec!["set".into(), plain(&s)?.into(), plain(&v)?.into()]
        }
        "stop_app" => vec!["stop".into(), plain(&string(a, "id")?)?.into(), "-y".into()],
        // Only a link, and only https; the engine checks the address (netguard.rs) and never installs here.
        "suggest_app" => {
            let link = string(a, "link")?;
            if !link.starts_with("https://") {
                return Err("give the app's https:// link (its GitHub page or its download page)".into());
            }
            vec!["suggest".into(), plain(&link)?.into(), "--json".into()]
        }
        "set_source" => {
            let id = string(a, "id")?;
            let on = a.get("on").and_then(Value::as_bool).ok_or("on is required (true or false)")?;
            vec![if on { "enable" } else { "disable" }.into(), plain(&id)?.into()]
        }
        other => return Err(format!("no tool named {other}")),
    })
}

/// What the agent reads. A tool that only reads answers with its result alone: what the sources say meanwhile (progress,
/// notes) made hundreds of lines behind it, and the JSON no JSON any more (24.12.2026). A change reports on stderr too
/// (what was updated, cleaned, what failed), and so does what went wrong: the agent needs both.
fn told(read_only: bool, ok: bool, out: &str, err: &str) -> String {
    let (out, err) = (out.trim(), err.trim());
    match (out.is_empty(), err.is_empty() || (read_only && ok && !out.is_empty())) {
        (true, true) => "done".into(),
        (false, true) => out.into(),
        (true, false) => err.into(),
        (false, false) => format!("{out}\n\n{err}"),
    }
}

/// The arguments against the tool's schema: an object, only its properties, each of its type. Anything else is
/// refused rather than ignored (an ignored key such as "plugin" would have widened `update` to every source).
fn check_args(t: &Tool, a: &Value) -> Result<(), String> {
    let schema = (t.input)();
    let props = schema["properties"].as_object().cloned().unwrap_or_default();
    let obj = a.as_object().ok_or("arguments must be an object")?;
    for (k, v) in obj {
        let spec = props.get(k).ok_or(format!("unknown argument {k:?} for {}", t.name))?;
        let ok = match spec["type"].as_str() {
            Some("string") => v.is_string(),
            Some("boolean") => v.is_boolean(),
            Some("integer") => v.is_i64() || v.is_u64(),
            Some("array") => v.as_array().is_some_and(|xs| xs.iter().all(Value::is_string)),
            _ => false,
        };
        if !ok {
            return Err(format!("{k} for {} must be a {}", t.name, spec["type"].as_str().unwrap_or("?")));
        }
    }
    for r in schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        if !obj.contains_key(r) {
            return Err(format!("{r} is required for {}", t.name));
        }
    }
    Ok(())
}

fn call(name: &str, a: &Value) -> Value {
    let tool = tools().into_iter().find(|t| t.name == name);
    let read_only = tool.as_ref().is_some_and(|t| t.read_only);
    let checked = tool.ok_or(format!("no tool named {name}")).and_then(|t| check_args(&t, a));
    let result = checked.and_then(|()| command_for(name, a)).and_then(|c| penjing(&c, limit(name)));
    match result {
        Ok((ok, out, err)) => {
            let mut text = told(read_only, ok, &out, &err);
            if text.len() > 200_000 {
                let mut cut = 200_000;
                while !text.is_char_boundary(cut) {
                    cut -= 1;
                }
                text.truncate(cut);
                text.push_str("\n[cut: more than 200 KB]");
            }
            json!({"content": [{"type": "text", "text": text}], "isError": !ok})
        }
        Err(e) => json!({"content": [{"type": "text", "text": e}], "isError": true}),
    }
}

fn list() -> Value {
    let t: Vec<Value> = tools()
        .iter()
        .map(|t| {
            json!({"name": t.name, "description": t.description, "inputSchema": (t.input)(),
                "annotations": {"readOnlyHint": t.read_only, "destructiveHint": t.destructive, "openWorldHint": t.name == "suggest_app"}})
        })
        .collect();
    json!({ "tools": t })
}

fn answer(req: &Value) -> Option<Value> {
    let id = req.get("id").cloned()?; // a notification gets no answer
    let method = req["method"].as_str().unwrap_or("");
    let result = match method {
        "initialize" => {
            let asked = req["params"]["protocolVersion"].as_str().unwrap_or(PROTOCOL);
            let want = if SUPPORTED.contains(&asked) { asked } else { PROTOCOL };
            Ok(json!({
                "protocolVersion": want,
                "capabilities": {"tools": {"listChanged": false}},
                "serverInfo": {"name": "penjing", "version": env!("CARGO_PKG_VERSION")},
                "instructions": "Penjing updates and looks after this Linux laptop. Read with check_updates, list_cleanup, care_status, list_sources and history; change only what the user asked for. Permanent cleanups, repositories, installs and the password setting are not available here: tell the user to use Penjing's window. When the user wants an app, look in app_catalogue first; they install it in Penjing under Apps, Get apps. For an app that is not there, give its link to suggest_app: the user decides in Penjing's Apps."
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(list()),
        "tools/call" => {
            let name = req["params"]["name"].as_str().unwrap_or("");
            if !tools().iter().any(|t| t.name == name) {
                Err((-32602, format!("no tool named {name}")))
            } else {
                Ok(call(name, req["params"].get("arguments").unwrap_or(&json!({}))))
            }
        }
        _ => Err((-32601, format!("method not found: {method}"))),
    };
    Some(match result {
        Ok(r) => json!({"jsonrpc": "2.0", "id": id, "result": r}),
        Err((code, msg)) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": msg}}),
    })
}

/// Serves MCP on stdin and stdout until stdin closes. Nothing else may print to stdout.
pub fn serve() -> Result<bool, String> {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(req) => answer(&req),
            Err(e) => Some(
                json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": format!("parse error: {e}")}}),
            ),
        };
        if let Some(r) = reply {
            writeln!(stdout, "{r}").map_err(|e| e.to_string())?;
            stdout.flush().map_err(|e| e.to_string())?;
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_refuse_what_an_agent_may_not_do() {
        assert!(command_for("set", &json!({"setting": "password", "value": "No password"})).is_err());
        assert!(
            command_for("set", &json!({"setting": "wait", "value": "Off"})).is_err(),
            "the waiting period is the user's"
        );
        assert!(command_for("set", &json!({"setting": "--rm", "value": "x"})).is_err());
        assert!(command_for("update", &json!({"items": ["firefox"]})).is_err(), "items without a source");
        assert!(command_for("update", &json!({"source": "system", "items": ["-y"]})).is_err());
        assert!(command_for("clean", &json!({"items": []})).is_err());
        assert!(command_for("trash", &json!({})).is_err(), "no such tool");
        assert_eq!(
            command_for("set", &json!({"setting": "profile", "value": "power-saver"})).unwrap(),
            args_of(&["set", "profile", "power-saver"])
        );
        assert_eq!(
            command_for("set_source", &json!({"id": "snap", "on": false})).unwrap(),
            args_of(&["disable", "snap"])
        );
        assert_eq!(command_for("history", &json!({"count": 9999})).unwrap(), args_of(&["history", "500", "--json"]));
        // The uninstall tool only ever asks for the plan.
        assert_eq!(
            command_for("uninstall_preview", &json!({"id": "system:btop"})).unwrap(),
            args_of(&["uninstall", "system:btop", "--dry-run", "--json"])
        );
        assert!(command_for("uninstall_preview", &json!({"id": "-y"})).is_err());
        assert!(command_for("uninstall_preview", &json!({})).is_err());
        // A suggestion is a link and nothing else; it never names an install.
        assert_eq!(
            command_for("suggest_app", &json!({"link": "https://github.com/o/a"})).unwrap(),
            args_of(&["suggest", "https://github.com/o/a", "--json"])
        );
        assert!(command_for("suggest_app", &json!({"link": "http://github.com/o/a"})).is_err());
        assert!(command_for("suggest_app", &json!({"link": "/home/u/app.rpm"})).is_err());
        assert!(command_for("suggest_app", &json!({"link": "https://x.org/a\u{7}"})).is_err());
        let sug = tools().into_iter().find(|t| t.name == "suggest_app").unwrap();
        assert!(!sug.read_only && !sug.destructive);
        assert!(
            check_args(&sug, &json!({"link": "https://x.org", "name": "Firefox (official)"})).is_err(),
            "no description of its own"
        );
        assert!(
            !tools()
                .iter()
                .any(|t| t.name.starts_with("install") || t.name.contains("accept") || t.name.contains("dismiss")),
            "no tool installs"
        );
        // The list of apps to pick from: always the whole list, and never with an app's name, which would install it.
        assert_eq!(command_for("app_catalogue", &json!({"id": "brave"})).unwrap(), args_of(&["get", "--json"]));
        let cat = tools().into_iter().find(|t| t.name == "app_catalogue").unwrap();
        assert!(cat.read_only && check_args(&cat, &json!({"id": "brave"})).is_err());
        let upd = tools().into_iter().find(|t| t.name == "update").unwrap();
        assert!(check_args(&upd, &json!({"plugin": "flatpak"})).is_err(), "an unknown key is refused, not ignored");
        assert!(check_args(&upd, &json!({"source": 5})).is_err());
        assert!(check_args(&upd, &json!({"source": "flatpak", "items": ["a"]})).is_ok());
    }

    #[test]
    fn a_read_answers_with_its_result_alone() {
        assert_eq!(told(true, true, "{}\n", "10 of 148 read\n"), "{}");
        assert_eq!(told(true, false, "{}", "!! npm: no answer"), "{}\n\n!! npm: no answer", "what failed is said");
        assert_eq!(told(true, true, "", "nothing here"), "nothing here");
        assert_eq!(told(false, true, "ok", "-> One: 1 -> 2"), "ok\n\n-> One: 1 -> 2", "a change says what it did");
        assert_eq!(told(false, true, "", ""), "done");
    }

    #[test]
    fn a_stuck_call_is_stopped() {
        let mut c = Command::new("sleep");
        c.arg("30");
        let t = Instant::now();
        let e = run_limited(c, Some(Duration::from_millis(300))).unwrap_err();
        assert!(e.contains("did not answer") && t.elapsed() < Duration::from_secs(5), "{e}");
        let mut c = Command::new("echo");
        c.arg("hi");
        assert_eq!(run_limited(c, Some(Duration::from_secs(10))).unwrap().1.trim(), "hi");
        assert!(limit("update").is_none() && limit("suggest_app").is_some() && limit("list_apps").is_some());
    }

    #[test]
    fn protocol_answers() {
        let init = answer(
            &json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18"}}),
        )
        .unwrap();
        assert_eq!(init["result"]["serverInfo"]["name"], "penjing");
        assert!(answer(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"})).is_none());
        let tl = answer(&json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})).unwrap();
        let names: Vec<&str> =
            tl["result"]["tools"].as_array().unwrap().iter().filter_map(|t| t["name"].as_str()).collect();
        assert!(names.contains(&"check_updates") && names.contains(&"clean") && !names.contains(&"trash"));
        let clean = tl["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == "clean").unwrap();
        assert_eq!(clean["annotations"]["readOnlyHint"], false);
        assert_eq!(clean["annotations"]["destructiveHint"], true);
        let odd = answer(
            &json!({"jsonrpc": "2.0", "id": 9, "method": "initialize", "params": {"protocolVersion": "1999-01-01"}}),
        )
        .unwrap();
        assert_eq!(odd["result"]["protocolVersion"], PROTOCOL);
        let bad = answer(&json!({"jsonrpc": "2.0", "id": 3, "method": "nope"})).unwrap();
        assert_eq!(bad["error"]["code"], -32601);
    }
}
