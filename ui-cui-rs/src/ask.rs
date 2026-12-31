//! The question asked before every change, in one shape: a title that names the thing and the count, then three
//! short lines. What happens. What it may ask (the system's password dialog). Whether it can be undone.
//! Only text is made here (so it can be tested); main.rs draws it and runs the change when the user agrees.

use crate::model::{Check, CleanItem, PluginRow};
use crate::util::human;

/// What the dialog says. `final_` is true when the change cannot be undone: the third line then has a warning
/// mark instead of a tick. `danger` is more: it removes something.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Words {
    pub title: String,
    pub happens: String,
    pub asks: String,
    pub undo: String,
    pub final_: bool,
    /// The button is red: the change removes something for good.
    pub danger: bool,
    pub action: String,
}

/// The password sentence. `once`: a batch asks one time, whatever it installs.
fn password(once: bool) -> &'static str {
    if once {
        "It may ask for your password once, in the system's dialog."
    } else {
        "It may ask for your password, in the system's dialog."
    }
}

pub fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// Update all: how many updates, from how many sources, and what is left out.
pub fn update_all(check: &Check) -> Words {
    let mut sources = 0;
    let mut n = 0;
    let mut left_out = vec![];
    let mut kept = false;
    for p in &check.plugins {
        let ups = p.result.updates.iter().filter(|u| !u.unsure).count();
        if p.manual {
            if ups > 0 {
                left_out.push(if p.plugin == "lpf" { "What this computer builds itself" } else { "Firmware" });
            }
        } else if ups > 0 {
            sources += 1;
            n += ups;
            kept |= p.plugin == "github-release";
        }
    }
    let mut happens = String::from("Penjing installs the new versions now. Open apps are skipped.");
    for what in left_out {
        happens.push_str(&format!(" {what} is not included: update it from its own card."));
    }
    Words {
        title: format!("Update {} from {}?", plural(n, "app", "apps"), plural(sources, "source", "sources")),
        happens,
        asks: password(true).into(),
        undo: if kept {
            "Most updates cannot be taken back. Where Penjing keeps the old version, Apps has a Go back button afterwards."
        } else {
            "Penjing cannot take these updates back."
        }
        .into(),
        final_: true,
        danger: false,
        action: "Update all".into(),
    }
}

/// One item. Short on purpose: it is asked often. Only apps from GitHub are skipped when open (the engine asks the
/// source whether the app runs); a system package or a Flatpak is not.
pub fn update_one(plugin: &str, name: &str) -> Words {
    if plugin == "lpf" {
        return build(name);
    }
    let mut happens = format!("Penjing installs the new version of {name} now.");
    let mut undo = "Penjing cannot take this update back.";
    if plugin == "github-release" {
        happens.push_str(" If it is open, it is skipped.");
        undo = "If Penjing can keep the old version, Apps has a Go back button for it afterwards.";
    }
    Words {
        title: format!("Update {name}?"),
        happens,
        asks: password(false).into(),
        undo: undo.into(),
        final_: true,
        danger: false,
        action: "Update".into(),
    }
}

/// An app that lpf builds here from its maker's files: the first time, or again for a new version.
fn build(name: &str) -> Words {
    Words {
        title: format!("Build {name} on this computer?"),
        happens: format!(
            "lpf downloads {name} from its maker and makes a package of it here. This can take some minutes. Then it installs the package."
        ),
        asks: "lpf opens its own windows: the licence, which package to install, and your password.".into(),
        undo: "You can uninstall it later in Apps.".into(),
        final_: false,
        danger: false,
        action: "Build".into(),
    }
}

/// The app a package only builds: "lpf-spotify-client" holds the way to build spotify-client here.
pub fn builder_of(package: &str) -> Option<&str> {
    package.strip_prefix("lpf-").filter(|app| !app.is_empty() && *app != "gui")
}

/// An app back to the version its last update replaced.
pub fn go_back(name: &str, version: &str) -> Words {
    Words {
        title: format!("Put {name} back to {version}?"),
        happens: "Penjing kept this version at the last update and puts it back. Close the app first.".into(),
        asks: "It does not ask for a password.".into(),
        undo: "An older version may not read all of its newer settings. The newer version stays in Updates, but Update all leaves it alone.".into(),
        final_: true,
        danger: false,
        action: "Go back".into(),
    }
}

/// Penjing itself.
pub fn update_own(version: &str) -> Words {
    Words {
        title: format!("Update Penjing to {version}?"),
        happens: "Penjing installs its new version, then closes and opens again. Your other updates stay in the list."
            .into(),
        asks: password(false).into(),
        undo: "Your settings, your apps and the history stay.".into(),
        final_: false,
        danger: false,
        action: "Update and reopen".into(),
    }
}

/// The Clean button says what is ticked: "Clean 4 items, 2.1 GB", or "Nothing selected".
pub fn clean_label(picked: &[&CleanItem]) -> String {
    let bytes: f64 = picked.iter().filter_map(|i| i.bytes).sum();
    match picked.len() {
        0 => "Nothing selected".into(),
        n if bytes > 0.0 => format!("Clean {}, {}", plural(n, "item", "items"), human(bytes)),
        n => format!("Clean {}", plural(n, "item", "items")),
    }
}

/// Select all: the items ticked at first anyway, never what cannot be undone, nor what the plugin leaves unticked
/// so that you look first (unused packages, old kernels, settings of removed apps), nor information.
pub fn select_all_ticks(it: &CleanItem) -> bool {
    it.ticked_at_first()
}

/// A package removal: a system item the plugin leaves unticked (unused packages, old kernels). It is removed by
/// the package manager, not moved to the Trash, and the package manager can install it again.
fn package_removal(i: &CleanItem) -> bool {
    i.root && !i.permanent && i.default == Some(false)
}

/// How the items that are not gone for good come back, as each plugin says it (`back`). `alone`: nothing else is ticked.
fn comes_back(rest: &[&CleanItem], alone: bool, listed: impl Fn(&[String]) -> String) -> Vec<String> {
    let names = |l: &[&CleanItem]| -> Vec<String> {
        l.iter().map(|i| if i.name.is_empty() { i.id.clone() } else { i.name.clone() }).collect()
    };
    let (trash, other): (Vec<_>, Vec<_>) = rest.iter().copied().partition(|i| i.back.contains("the Trash"));
    // "Downloaded again when needed." comes by itself; "Download it again" is the person's to do.
    let (again, others): (Vec<_>, Vec<_>) = other.into_iter().partition(|i| i.back.contains(" again when "));
    let mut out = vec![];
    if !trash.is_empty() {
        let all = alone && trash.len() == rest.len();
        let what = match (all, trash.len()) {
            (true, 1) => "It goes to the Trash".to_string(),
            (true, _) => "All of it goes to the Trash".to_string(),
            _ => format!("To the Trash: {}", listed(&names(&trash))),
        };
        out.push(format!("{what}. You can restore it until the Trash is emptied."));
    }
    if !again.is_empty() {
        out.push("Downloads and caches come back by themselves when they are needed.".into());
    }
    // The rest in the plugin's own words, for the first three.
    for (i, name) in others.iter().zip(names(&others)).take(3) {
        let back = if i.back.is_empty() { "Penjing can't tell whether it comes back." } else { &i.back };
        out.push(format!("{name}: {back}"));
    }
    if others.len() > 3 {
        out.push(format!("Open the other {} in the list to see how to get them back.", others.len() - 3));
    }
    out
}

/// Clean selected. `picked` are the ticked items (information rows are never among them).
pub fn clean(picked: &[&CleanItem]) -> Words {
    let n = picked.len();
    let bytes: f64 = picked.iter().filter_map(|i| i.bytes).sum();
    let name = |i: &CleanItem| if i.name.is_empty() { i.id.clone() } else { i.name.clone() };
    let gone: Vec<String> = picked.iter().filter(|i| i.permanent).map(|i| name(i)).collect();
    let only_trash = !gone.is_empty() && picked.iter().filter(|i| i.permanent).all(|i| i.id == "trash");
    let size = if bytes > 0.0 { format!(", {}", human(bytes)) } else { String::new() };
    let shown: Vec<String> = picked.iter().take(3).map(|i| name(i)).collect();
    let more = if n > 3 { format!(" and {} more", n - 3) } else { String::new() };
    let listed = |v: &[String]| {
        let list = v.iter().take(4).cloned().collect::<Vec<_>>().join(", ");
        let rest = if v.len() > 4 { format!(" and {} more", v.len() - 4) } else { String::new() };
        format!("{list}{rest}")
    };
    // Each line true for what is ticked: what is gone for good, what the package manager removes, the rest.
    let removed: Vec<String> = picked.iter().filter(|i| package_removal(i)).map(|i| name(i)).collect();
    let mut undo = vec![];
    if !gone.is_empty() {
        undo.push(format!("Cannot be undone: {}.", listed(&gone)));
    }
    if !removed.is_empty() {
        undo.push(format!(
            "Removed, not moved to the Trash: {}. The package manager can install them again.",
            listed(&removed)
        ));
    }
    let rest: Vec<&CleanItem> = picked.iter().filter(|i| !i.permanent && !package_removal(i)).copied().collect();
    undo.extend(comes_back(&rest, undo.is_empty(), listed));
    let undo = undo.join(" ");
    let action = match (gone.is_empty(), only_trash) {
        (true, _) => "Clean",
        (false, true) => "Empty and clean",
        (false, false) => "Remove and clean",
    };
    // One item: what is lost, in its own words.
    let lose =
        if n == 1 && !picked[0].lose.is_empty() { format!(" You lose: {}", picked[0].lose) } else { String::new() };
    Words {
        title: format!("Clean {}{size}?", plural(n, "item", "items")),
        happens: format!("Penjing removes {}{more} now.{lose}", shown.join(", ")),
        asks: if picked.iter().any(|i| i.root) {
            password(true).into()
        } else {
            "It does not ask for a password.".into()
        },
        undo,
        final_: !gone.is_empty(),
        danger: !gone.is_empty(),
        action: action.into(),
    }
}

/// Add a vendor's repository and install its app. `existing`: the repository is already there, so only the app
/// is installed.
pub fn add_repo(id: &str, vendor: &str, package: &str, existing: bool) -> Words {
    if existing {
        return Words {
            title: format!("Install {vendor} from its repository?"),
            happens: format!("Penjing installs {package} from {vendor}'s own signed repository."),
            asks: password(false).into(),
            undo: "You can remove the app with your package manager.".into(),
            final_: false,
            danger: false,
            action: "Install".into(),
        };
    }
    Words {
        title: format!("Add the {vendor} repository?"),
        happens: format!(
            "Penjing checks its signing key, adds it, then installs {package}. It then updates with System packages."
        ),
        asks: password(false).into(),
        undo: format!("You can remove the repository later with: penjing repo remove {id}"),
        final_: false,
        danger: false,
        action: "Add and install".into(),
    }
}

/// Install an app of the list in Get apps (`penjing get ID -y`).
pub fn get(name: &str, by: &str, way: &str) -> Words {
    Words {
        title: format!("Install {name}?"),
        happens: match way {
            "repository" => format!(
                "Penjing checks the signing key of {by}, adds its repository, then installs {name}. It updates with System packages."
            ),
            "releases" => format!(
                "Penjing downloads {name} from {by}'s own releases, checks it, and installs it. Penjing keeps it up to date."
            ),
            "npm" => format!(
                "Penjing installs {name}, {by}'s own package on npm, with npm. It updates with npm global packages."
            ),
            _ => format!(
                "Penjing installs {name} from Flathub, where {by} is verified as its maker. It updates with Flatpak apps."
            ),
        },
        asks: password(false).into(),
        undo: "You can uninstall it later.".into(), // not "in Apps": Docker has no launcher, so it is not listed there
        final_: false,
        danger: false,
        action: "Install".into(),
    }
}

/// Install an app from its Flathub page (`penjing add LINK --write -y`).
pub fn flathub(name: &str, verified: bool) -> Words {
    let who = if verified { "" } else { " Flathub has not checked who publishes it there." };
    Words {
        title: format!("Install {name}?"),
        happens: format!("Penjing installs {name} from Flathub.{who} It updates with Flatpak apps."),
        asks: password(false).into(),
        undo: "You can uninstall it later in Apps.".into(),
        final_: false,
        danger: false,
        action: "Install".into(),
    }
}

/// Install a package from the system's own repositories (`penjing packages install NAME -y`).
pub fn get_package(name: &str, source: Option<&str>) -> Words {
    let from = source.map_or_else(|| "your system's repositories".to_string(), |s| format!("your system's source {s}"));
    let mut happens = format!("Penjing installs {name} from {from}, with what it needs. Nothing is removed for it.");
    if let Some(app) = builder_of(name) {
        happens.push_str(&format!(" It is only the builder: Penjing then asks whether to build {app} itself."));
    }
    Words {
        title: format!("Install {name}?"),
        happens,
        asks: password(false).into(),
        undo: "You can uninstall it later, here in Packages.".into(),
        final_: false,
        danger: false,
        action: "Install".into(),
    }
}

/// Install an app an agent suggested (`penjing suggestions accept ID -y`). Names the source and the publisher
/// again, as the engine read them: never words of the agent's.
pub fn suggested(name: &str, source: &str, owner: &str, installed: bool, repo: bool) -> Words {
    let (title, happens, action) = if installed {
        (
            format!("Keep {name} up to date?"),
            format!("{name} is installed already. Penjing adds it, with updates from {source}."),
            "Add",
        )
    } else if repo {
        (
            format!("Install {name}?"),
            format!("Penjing checks the signing key of {source}, adds it, then installs {name}."),
            "Install",
        )
    } else {
        (
            format!("Install {name}?"),
            format!("Penjing installs {name} from {source}, published by {owner}, and keeps it up to date."),
            "Install",
        )
    };
    Words {
        title,
        happens,
        asks: password(false).into(),
        undo: "You can uninstall it later in Apps.".into(),
        final_: false,
        danger: false,
        action: action.into(),
    }
}

/// Set up a source: install what it needs.
pub fn setup_source(p: &PluginRow) -> Words {
    let name = if p.name.is_empty() { p.id.as_str() } else { p.name.as_str() };
    let needs = if p.setup.is_empty() { "what it needs".to_string() } else { p.setup.join(", ") };
    Words {
        title: format!("Set up {name}?"),
        happens: format!("Penjing installs {needs}, so it can update from {name}."),
        asks: password(false).into(),
        undo: "Penjing cannot take it out again. Your package manager can.".into(),
        final_: true,
        danger: false,
        action: "Set up".into(),
    }
}

/// Switch off a package source that is gone.
pub fn source_off(name: &str) -> Words {
    Words {
        title: "Turn this source off?".into(),
        happens: format!("Your system stops asking \"{name}\" for updates. What came from it stays installed."),
        asks: password(false).into(),
        undo: "You can turn it on again: penjing repo on, with its id, in a terminal.".into(),
        final_: false,
        danger: false,
        action: "Turn off".into(),
    }
}

/// The battery charge limit.
pub fn charge_limit(value: &str, unit: &str, max: f32) -> Words {
    Words {
        title: format!("Stop charging at {value}{unit}?"),
        happens: "Penjing sets the limit on this laptop. It stays after a restart.".into(),
        asks: password(false).into(),
        undo: format!("Set it back to {max:.0}{unit} to turn the limit off."),
        final_: false,
        danger: false,
        action: "Set the limit".into(),
    }
}

/// Stop an app from the Memory list.
pub fn stop(name: &str) -> Words {
    Words {
        title: format!("Stop {name}?"),
        happens: "It closes at once.".into(),
        asks: "It does not ask for a password.".into(),
        undo: "Cannot be undone: unsaved work in it may be lost.".into(),
        final_: true,
        danger: true,
        action: "Stop".into(),
    }
}

/// Clear one app's cache folder.
pub fn clear(app: &str, folder: &str, bytes: f64) -> Words {
    Words {
        title: format!("Clear the cache of {app}?"),
        happens: format!(
            "~/{folder} ({}) moves to the Trash. {app} makes it again, so it may start slower once.",
            human(bytes)
        ),
        asks: "It does not ask for a password.".into(),
        undo: "Files go to the Trash. Until it is emptied, you can restore them.".into(),
        final_: false,
        danger: false,
        action: "Move to the Trash".into(),
    }
}

/// Move every old screenshot of the list to the Trash.
pub fn trash_old(what: &str, count: f64, bytes: f64, days: f64) -> Words {
    Words {
        title: format!("Move {count:.0} old {what} to the Trash?"),
        happens: format!(
            "All {what} in the list go, not only the ones shown: {} from more than {days:.0} days ago. Newer ones stay.",
            human(bytes)
        ),
        asks: "It does not ask for a password.".into(),
        undo: "Files go to the Trash. Until it is emptied, you can restore them.".into(),
        final_: false,
        danger: false,
        action: "Move to the Trash".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::parse;

    #[test]
    fn a_suggestion_names_its_source() {
        let w = suggested("T3 Code", "GitHub releases of pingdotgg/t3code", "pingdotgg on GitHub", false, false);
        assert_eq!(w.title, "Install T3 Code?");
        assert!(w.happens.contains("pingdotgg/t3code") && w.happens.contains("pingdotgg on GitHub"));
        assert!(!w.danger);
        assert_eq!(suggested("X", "s", "o", true, false).action, "Add");
    }

    fn check() -> Check {
        parse(
            br#"{"plugins":[
            {"plugin":"system","name":"System packages","result":{"updates":[{"id":"a"},{"id":"b"},{"id":"c","unsure":true}]}},
            {"plugin":"flatpak","name":"Flatpak","result":{"updates":[{"id":"d"}]}},
            {"plugin":"fwupd","name":"Firmware","manual":true,"result":{"updates":[{"id":"f"}]}},
            {"plugin":"snap","name":"Snap","result":{"updates":[]}}]}"#,
        )
        .unwrap()
    }

    fn item(id: &str, bytes: f64, root: bool, permanent: bool) -> CleanItem {
        CleanItem { id: id.into(), name: id.into(), bytes: Some(bytes), root, permanent, ..Default::default() }
    }

    #[test]
    fn update_all_names_the_count_and_the_sources() {
        let w = update_all(&check());
        assert_eq!(w.title, "Update 3 apps from 2 sources?");
        assert!(w.happens.contains("Open apps are skipped") && w.happens.contains("Firmware is not included"), "{w:?}");
        assert!(w.asks.contains("once"), "{w:?}");
        assert_eq!(w.undo, "Penjing cannot take these updates back.");
        let c: Check =
            parse(br#"{"plugins":[{"plugin":"github-release","result":{"updates":[{"id":"a"}]}}]}"#).unwrap();
        assert!(update_all(&c).undo.contains("Go back"), "an app Penjing unpacks keeps its old version");
    }

    #[test]
    fn a_builder_says_that_it_is_not_the_app() {
        assert!(get_package("lpf-spotify-client", None).happens.contains("only the builder"));
        assert!(!get_package("lpf-gui", None).happens.contains("builder") && builder_of("lpf").is_none());
        let w = update_one("lpf", "spotify-client");
        assert!(w.asks.contains("licence") && w.action == "Build", "{w:?}");
        let c: Check =
            parse(br#"{"plugins":[{"plugin":"lpf","manual":true,"result":{"updates":[{"id":"x"}]}}]}"#).unwrap();
        let w = update_all(&c);
        assert!(w.happens.contains("builds itself is not included") && !w.happens.contains("Firmware"), "{w:?}");
    }

    #[test]
    fn one_app_one_source() {
        let c: Check = parse(br#"{"plugins":[{"plugin":"flatpak","result":{"updates":[{"id":"d"}]}}]}"#).unwrap();
        assert_eq!(update_all(&c).title, "Update 1 app from 1 source?");
        assert!(!update_all(&c).happens.contains("Firmware"));
    }

    #[test]
    fn going_back_says_what_it_costs() {
        let w = go_back("T3 Code", "0.1.9");
        assert_eq!(w.title, "Put T3 Code back to 0.1.9?");
        assert!(w.happens.contains("Close the app first") && w.undo.contains("newer settings") && w.final_, "{w:?}");
        assert!(update_one("github-release", "T3 Code").undo.contains("Go back"));
        assert!(update_one("system", "Firefox").undo.contains("cannot take this update back"));
    }

    #[test]
    fn a_single_update_is_short() {
        let w = update_one("system", "Firefox");
        assert_eq!(w.title, "Update Firefox?");
        assert!(!w.happens.contains("skipped"));
        assert!(update_one("github-release", "Zellij").happens.contains("skipped"));
    }

    #[test]
    fn clean_says_what_cannot_be_undone() {
        let cache = CleanItem { back: "Downloaded again when needed.".into(), ..item("pkg-cache", 1e9, true, false) };
        let (a, b) = (cache, item("trash", 5e8, false, true));
        let w = clean(&[&a, &b]);
        assert_eq!(w.title, "Clean 2 items, 1.4 GB?");
        assert!(w.final_ && w.undo.starts_with("Cannot be undone: trash.") && w.action == "Empty and clean", "{w:?}");
        let w = clean(&[&a]);
        assert!(!w.final_ && w.undo == "Downloads and caches come back by themselves when they are needed.", "{w:?}");
        assert!(w.asks.contains("password once"));
        let w = clean(&[&b]);
        assert!(w.asks.contains("does not ask"), "{w:?}");
    }

    #[test]
    fn clean_says_how_each_kind_comes_back() {
        let of = |id: &str, back: &str| CleanItem { back: back.into(), ..item(id, 1e8, false, false) };
        let old = of("old-app", "From the Trash, until it is emptied.");
        let older = of("older-app", "From the Trash, until it is emptied.");
        let cache = of("uv-cache", "uv downloads them again when needed.");
        let vm = of("claude-vm", "Penjing can't tell whether Claude would make all of it again.");
        assert_eq!(clean(&[&old]).undo, "It goes to the Trash. You can restore it until the Trash is emptied.");
        assert!(clean(&[&old, &older]).undo.starts_with("All of it goes to the Trash."));
        assert_eq!(
            clean(&[&old, &cache, &vm]).undo,
            "To the Trash: old-app. You can restore it until the Trash is emptied. Downloads and caches come back by \
             themselves when they are needed. claude-vm: Penjing can't tell whether Claude would make all of it again."
        );
        let image = of("podman-old", "Download them again, if they are still offered.");
        assert_eq!(clean(&[&image]).undo, "podman-old: Download them again, if they are still offered.");
        assert!(
            clean(&[&image, &image, &image, &image, &vm])
                .undo
                .ends_with("Open the other 2 in the list to see how to get them back.")
        );
        assert!(!clean(&[&cache]).undo.contains("Trash"), "a cache does not go to the Trash");
        assert!(clean(&[&of("x", "")]).undo.contains("can't tell"), "a plugin that does not say");
    }

    #[test]
    fn the_clean_button_says_what_is_ticked() {
        let (a, b) = (item("cache", 1.5e9, false, false), item("logs", 6e8, true, false));
        let unknown = CleanItem { id: "pip".into(), bytes: None, holds: Some(3e8), ..Default::default() };
        assert_eq!(clean_label(&[]), "Nothing selected");
        assert_eq!(clean_label(&[&a]), format!("Clean 1 item, {}", human(1.5e9)));
        assert_eq!(clean_label(&[&a, &b, &unknown]), format!("Clean 3 items, {}", human(2.1e9)));
        assert_eq!(clean_label(&[&unknown]), "Clean 1 item");
    }

    #[test]
    fn select_all_leaves_out_what_cannot_be_undone() {
        assert!(select_all_ticks(&item("cache", 1.0, false, false)));
        let look_first = CleanItem { default: Some(false), ..item("old-kernels", 1.0, true, false) };
        assert!(!select_all_ticks(&look_first), "look first stays the person's to tick");
        let settings = CleanItem { default: Some(false), ..item("leftover-settings", 1.0, false, false) };
        assert!(!select_all_ticks(&settings));
        assert!(!select_all_ticks(&item("trash", 1.0, false, true)));
        assert!(!select_all_ticks(&CleanItem { info: true, ..item("big", 1.0, false, false) }));
    }

    #[test]
    fn a_package_removal_is_not_said_to_go_to_the_trash() {
        let kernels =
            CleanItem { name: "Old kernels".into(), default: Some(false), ..item("old-kernels", 2e8, true, false) };
        let unused =
            CleanItem { name: "Unused packages".into(), default: Some(false), ..item("autoremove", 1e8, true, false) };
        let w = clean(&[&kernels, &unused]);
        assert_eq!(
            w.undo,
            "Removed, not moved to the Trash: Old kernels, Unused packages. The package manager can install them again."
        );
        assert!(!w.undo.contains("goes to the Trash"), "{w:?}");
        let cache = CleanItem { back: "Downloaded again when needed.".into(), ..item("pkg-cache", 1e8, true, false) };
        let w = clean(&[&kernels, &cache]);
        assert!(
            w.undo.contains("Removed, not moved to the Trash: Old kernels.")
                && w.undo.ends_with("come back by themselves when they are needed."),
            "{w:?}"
        );
        let trash = item("trash", 1e8, false, true);
        let w = clean(&[&trash, &kernels]);
        assert!(w.undo.starts_with("Cannot be undone: trash. Removed, not moved to the Trash: Old kernels."), "{w:?}");
        assert!(!w.undo.contains("can't tell"), "{w:?}");
    }

    #[test]
    fn every_text_is_plain() {
        let p = PluginRow { id: "snap".into(), name: "Snap".into(), setup: vec!["snapd".into()], ..Default::default() };
        let all = [
            update_all(&check()),
            update_one("system", "Firefox"),
            update_own("0.3.8"),
            clean(&[&item("journal", 1e9, true, false)]),
            add_repo("anydesk", "AnyDesk", "anydesk", false),
            add_repo("anydesk", "AnyDesk", "anydesk", true),
            setup_source(&p),
            charge_limit("80", "%", 100.0),
            stop("Calculator"),
            clear("pip", ".cache/pip", 1e8),
        ];
        for w in all {
            for s in [&w.title, &w.happens, &w.asks, &w.undo] {
                assert!(!s.contains('\u{2014}') && !s.contains(" -- "), "{s}");
                assert!(s.chars().count() <= 120, "too long ({}): {s}", s.chars().count());
                assert!(s.ends_with('.') || s.ends_with('?') || s.contains("penjing repo remove"), "{s}");
            }
            assert!(w.title.ends_with('?'), "{}", w.title);
        }
    }
}
