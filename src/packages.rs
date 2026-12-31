//! `penjing packages`: every package of the system, not only the apps with a launcher; a search in the repositories; and
//! the install of one found there. The lists come from the package manager (plugins/system/packages.py). The install goes
//! through PackageKit as a setup restore does, which refuses a plan that removes something. A package is removed with
//! `penjing uninstall system:NAME`, with the same plan and the same refusals as an app.

use crate::installed::{self, App};
use crate::{plugin, removed, users_own};
use serde_json::Value;

pub fn run(rest: &[String], json: bool, yes: bool) -> Result<bool, String> {
    let words: Vec<&str> = rest.iter().map(String::as_str).collect();
    match words[..] {
        [] => {
            let v = plugin::find("system")?.call("packages", &[], false)?;
            show(&v, json, "packages");
            Ok(true)
        }
        ["search", ref text @ ..] if !text.is_empty() => {
            let v = plugin::find("system")?.call("search", &[&text.join(" ")], false)?;
            show(&v, json, "found");
            Ok(true)
        }
        ["install", name] => {
            users_own("installing a package")?;
            install(name, yes)
        }
        ["older", name] => {
            let v = ask_older(&[name])?;
            older_list(&v, json);
            Ok(true)
        }
        ["older", name, version] => {
            let plan = older_plan(name, version)?;
            if json {
                println!("{plan}");
            } else {
                describe(name, version, &plan);
            }
            Ok(plan["refused"].is_null())
        }
        ["go-back", name, version] => {
            users_own("putting a package back to an older version")?;
            go_older(name, version, yes)
        }
        _ => Err("packages [--json] | packages search TEXT [--json] | packages install NAME [-y] | packages older NAME [VERSION] \
                  [--json] | packages go-back NAME VERSION [-y]"
            .into()),
    }
}

fn show(v: &Value, json: bool, key: &str) {
    if json {
        println!("{v}");
        return;
    }
    let rows = v[key].as_array().map(Vec::as_slice).unwrap_or_default();
    for r in rows {
        let s = |k: &str| r[k].as_str().unwrap_or("");
        let state = match (key, r["have"].is_string(), r["orphan"] == Value::Bool(true)) {
            ("found", true, _) => "installed",
            (_, _, true) => "no source",
            _ => "",
        };
        println!("{:<40} {:<28} {:<10} {}", s("name"), s("version"), state, s("summary"));
    }
    if rows.is_empty() {
        println!("Nothing found.");
    } else if v["more"] == Value::Bool(true) {
        println!("... and more. Add a word to find fewer.");
    }
}

/// A package's name as rpm and dpkg allow it, never an option or a pattern.
fn plain_name(n: &str) -> bool {
    n.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
        && n.chars().all(|c| c.is_ascii_alphanumeric() || "+._-:~".contains(c))
}

fn install(name: &str, yes: bool) -> Result<bool, String> {
    if !plain_name(name) {
        return Err(format!("not a package name: {name:?}"));
    }
    if !yes && !crate::care::confirm(&format!("Install {name} from your system's repositories?"), false, false)? {
        println!("Nothing changed.");
        return Ok(true);
    }
    eprintln!("-> Installing {name}. Your system asks for your password.");
    let v = plugin::find("system")?.call("restore", &[name], true)?;
    let has = |k: &str| v[k].as_array().is_some_and(|a| a.iter().any(|x| x == name));
    if has("have") {
        println!("{name} is installed already.");
        return Ok(true);
    }
    // The system's own records, not what the installer said.
    if installed::manager().is_some_and(|m| removed::package_installed(m, name)) {
        println!("{name} is installed. It updates with System packages.");
        if let Some(app) = builder_of(name) {
            println!("It is only the builder. To build {app} itself now: penjing update -p lpf {app}");
            hide_lpf_icons();
        }
        return Ok(true);
    }
    let why = v["failed"][0]["error"].as_str().or_else(|| v["skipped"][0]["reason"].as_str());
    Err(format!("{name} is not installed: {}", why.unwrap_or("see the log above")))
}

/// The app that a package only builds: `lpf-NAME` holds the way to build NAME here (plugins/lpf).
fn builder_of(package: &str) -> Option<&str> {
    let app = package.strip_prefix("lpf-")?;
    std::path::Path::new("/usr/share/lpf/packages").join(app).is_dir().then_some(app)
}

/// lpf puts icons in the app menu for what Penjing's Build button does. That they stay is no reason to call the install failed.
fn hide_lpf_icons() {
    match plugin::find("lpf-menu").and_then(|p| p.call("set", &["lpf-icons", "new"], true)) {
        Ok(v) => v["notes"].as_array().into_iter().flatten().filter_map(Value::as_str).for_each(|n| println!("{n}")),
        Err(e) => eprintln!("!! lpf's icons stay in the app menu: {e}"),
    }
}

/// Said before a builder or what it built is uninstalled: the other one stays.
pub fn before_uninstall(id: &str) {
    let Some(package) = id.strip_prefix("system:") else { return };
    if let Some(app) = builder_of(package) {
        eprintln!("{package} is the builder of {app}: {app} stays, but gets no more updates.\n");
    } else if builder_of(&format!("lpf-{package}")).is_some() {
        eprintln!("Its builder stays: uninstall lpf-{package} too if you do not want {package} any more.\n");
    }
}

/// More than this many packages going back together is not one app any more: a part of the system would go back.
const MOST_BACK: usize = 25;

fn ask_older(args: &[&str]) -> Result<Value, String> {
    if !plain_name(args[0]) || args.get(1).is_some_and(|v| !plain_version(v)) {
        return Err(format!("not a package and a version: {}", args.join(" ")));
    }
    plugin::find("system")?.call("older", args, false)
}

fn plain_version(v: &str) -> bool {
    v.starts_with(|c: char| c.is_ascii_alphanumeric())
        && v.chars().all(|c| c.is_ascii_alphanumeric() || ".+~^_:-".contains(c))
}

fn older_list(v: &Value, json: bool) {
    if json {
        println!("{v}");
        return;
    }
    let s = |r: &Value, k: &str| r[k].as_str().unwrap_or("").to_string();
    let rows = v["versions"].as_array().map(Vec::as_slice).unwrap_or_default();
    println!("{} is on {}.", s(v, "name"), s(v, "installed"));
    if rows.is_empty() {
        println!("No source has an older version.");
    }
    for r in rows {
        println!("  {:<36} {}", s(r, "version"), s(r, "source"));
    }
}

/// What going back would change, and whether it may: `{"changes", "refused"}`. The package manager's own simulation, and
/// then Penjing's rules: never a part the system needs to run, never half the system at once.
fn older_plan(name: &str, version: &str) -> Result<Value, String> {
    let mut plan = ask_older(&[name, version])?;
    if plan["refused"].is_null()
        && let Some(why) = not_back(&names_of(&plan["changes"]))
    {
        plan["refused"] = why.into();
    }
    Ok(plan)
}

fn names_of(rows: &Value) -> Vec<&str> {
    rows.as_array().into_iter().flatten().filter_map(|c| c["name"].as_str()).collect()
}

fn not_back(names: &[&str]) -> Option<String> {
    if let Some(p) = names.iter().find(|n| crate::uninstall::protected(n)) {
        return Some(format!("{p} would go back too, and this computer needs it to run or to manage its software"));
    }
    (names.len() > MOST_BACK)
        .then(|| format!("{} packages would go back together, a whole part of your system", names.len()))
}

fn describe(name: &str, version: &str, plan: &Value) {
    if let Some(why) = plan["refused"].as_str() {
        println!("Penjing will not put {name} back to {version}: {why}.");
        return;
    }
    println!("What goes back:");
    for c in plan["changes"].as_array().into_iter().flatten() {
        let s = |k: &str| c[k].as_str().unwrap_or("?");
        println!("  {:<32} {} -> {}", s("name"), s("from"), s("to"));
    }
    println!(
        "An older version can miss security fixes. \"Update all\" then leaves the newer version alone until the next one."
    );
}

fn go_older(name: &str, version: &str, yes: bool) -> Result<bool, String> {
    let plan = older_plan(name, version)?;
    if !yes || !plan["refused"].is_null() {
        describe(name, version, &plan);
    }
    if !plan["refused"].is_null() {
        return Ok(false);
    }
    if !yes && !crate::care::confirm("Put it back?", false, false)? {
        println!("Nothing changed.");
        return Ok(true);
    }
    eprintln!("-> Putting {name} back to {version}. Your system asks for your password.");
    let v = plugin::find("system")?.call("go-older", &[name, version], true)?;
    let (back, failed) = (names_of(&v["back"]), v["failed"].as_array().map_or(0, Vec::len));
    if back.is_empty() {
        return Err(format!("{name} is not on {version}: nothing went back (see the log above)"));
    }
    crate::history::note(format!("{name}: back to {version}"));
    if failed > 0 {
        return Err(format!("only {} went back, {failed} did not (see the log above)", back.join(", ")));
    }
    println!(
        "{name} is back on {version}. \"Update all\" leaves the newer version alone; its own Update button takes it again."
    );
    Ok(true)
}

/// An installed package without a launcher, by its id `system:NAME`, as an app: for `penjing uninstall`.
pub fn as_app(id: &str) -> Option<App> {
    let name = id.strip_prefix("system:").filter(|n| plain_name(n))?;
    let m = installed::manager()?;
    removed::package_installed(m, name).then(|| App {
        id: id.into(),
        name: name.into(),
        source: "system",
        package: name.into(),
        icon: None,
        bytes: None,
        desktop_ids: vec![],
        launcher_files: vec![],
        installation: None,
        path: None,
        managed: None,
        installed: None,
        used: None,
        usage: None,
        back: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_the_system_needs_never_goes_back_nor_half_of_it() {
        assert_eq!(not_back(&["git", "git-core", "perl-Git"]), None);
        assert!(
            not_back(&["glib2", "NetworkManager-wifi"]).is_some_and(|w| w.starts_with("NetworkManager-wifi would"))
        );
        assert!(not_back(&["systemd-libs"]).is_some() && not_back(&["kernel-core"]).is_some());
        let many: Vec<String> = (0..=MOST_BACK).map(|n| format!("lib{n}x")).collect();
        assert!(
            not_back(&many.iter().map(String::as_str).collect::<Vec<_>>())
                .is_some_and(|w| w.starts_with("26 packages"))
        );
    }

    #[test]
    fn package_names_are_plain() {
        assert!(plain_name("gcc-c++") && plain_name("libfoo:i386") && plain_name("7zip") && plain_name("python3.13"));
        for bad in ["-y", "", "a b", "a;b", "*", "a*", "/etc/passwd", "@core", "../x", "a\n"] {
            assert!(!plain_name(bad), "{bad:?}");
        }
        assert!(plain_version("1:26.8.4.1-1.fc45") && plain_version("0.2.0^2024git-1") && plain_version("5.2~rc1"));
        assert!(!plain_version("-y") && !plain_version("1 2") && !plain_version("1;2") && !plain_version(""));
        assert!(as_app("flatpak:x").is_none() && as_app("system:-e").is_none());
    }
}
