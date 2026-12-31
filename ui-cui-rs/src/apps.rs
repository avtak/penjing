//! Apps: what is installed (with each app's own icon) and Uninstall, which opens a dialog built from the engine's
//! dry run (`penjing uninstall ID --dry-run --json`) and then runs `penjing uninstall ID -y ...` as a job with the
//! live log. The engine decides what goes and whether it may; this only shows it and passes the choice back.
//!
//! Above the list: apps an agent suggested (`penjing suggestions --json`), each with the link, where its updates
//! would come from and who publishes it, as the engine read them. Install asks first, then runs
//! `penjing suggestions accept ID -y`; Dismiss runs `penjing suggestions dismiss ID`.

use crate::cui::{Align, B, Color, FILL, Font, Icon, Justify, L, T, Texture, Tone, Ui, Variant, color, icon, pct, px};
use crate::model::{AppRow, Apps, Plan, Suggestion};
use crate::pages::{glass, panel};
use crate::util::{ago, found, human, label, safe_arg, visible};
use crate::{Act, Confirm, Data, ReadKind, View, argv, ask};
use std::collections::HashMap;

/// An app picked for removal: kept as it was when the dialog opened, so a list that reloads underneath cannot
/// change what the button removes.
pub struct Target {
    pub id: String,
    pub name: String,
}

pub struct AppsView {
    /// 0: the apps that are here; 1: Get apps (get.rs).
    pub tab: usize,
    pub search: crate::cui::TextBuf,
    /// An index of `SORTS`.
    pub sort: usize,
    /// Icon files loaded as textures, by path. None: it could not be read (the generic icon is drawn).
    textures: HashMap<String, Option<Texture>>,
    loaded_this_frame: usize,
    pub target: Option<Target>,
    pub open: bool,
    /// The leftovers' boxes, in the order of the plan's list.
    pub ticks: Vec<bool>,
    /// The plan the boxes belong to (its app's id).
    ticks_for: String,
    env_done: bool,
    /// When the suggestions were last asked for (CUI's clock): an agent may add one while the window is open.
    suggestions_at: f64,
}

impl AppsView {
    pub fn new() -> Self {
        Self {
            // For screenshots: PENJING_CUI_GET=1 opens Get apps.
            tab: usize::from(std::env::var_os("PENJING_CUI_GET").is_some()),
            search: crate::cui::TextBuf::new(200),
            sort: crate::look::load_sort("apps_sort").min(SORTS.len() - 1),
            textures: HashMap::new(),
            loaded_this_frame: 0,
            target: None,
            open: false,
            ticks: vec![],
            ticks_for: String::new(),
            env_done: false,
            suggestions_at: f64::NEG_INFINITY,
        }
    }

    /// The picture for an icon file, loaded when first asked for; a few per frame, so a long list does not stall one.
    fn texture(&mut self, ui: &Ui, path: &str) -> Option<Texture> {
        if let Some(t) = self.textures.get(path) {
            return *t;
        }
        if self.loaded_this_frame >= 6 {
            return None;
        }
        self.loaded_this_frame += 1;
        let t = if path.starts_with('/') { ui.image_load(path) } else { None };
        self.textures.insert(path.to_string(), t);
        t
    }

    /// More icons wait to be loaded: draw another frame soon.
    pub fn pending_icons(&self) -> bool {
        self.loaded_this_frame >= 6
    }

    /// Call once per frame, before drawing icons.
    pub fn begin_frame(&mut self) {
        self.loaded_this_frame = 0;
    }
}

fn source_label(row: &AppRow) -> &'static str {
    match row.source.as_str() {
        "system" => "System package",
        "flatpak" => "Flatpak",
        "snap" => "Snap",
        "appimage" => "AppImage",
        "penjing" => "Added with Penjing",
        _ => "App",
    }
}

fn title_block(ui: &Ui, title: &str, sub: &str) {
    ui.column(L::new().w(FILL).gap(6.0), |ui| {
        ui.text(title, T::new().font(Font::DISPLAY).size(28.0));
        if !sub.is_empty() {
            ui.text(sub, T::new().size(14.0).color(color::TEXT_SECONDARY));
        }
    });
}

fn row_sep(ui: &Ui) {
    ui.column(L::new().w(FILL).pad_x(20.0), super::cui::Ui::separator);
}

/// The app's own icon, or a plain one when it has none (or it is not loaded yet).
fn app_icon(ui: &Ui, view: &mut AppsView, path: Option<&str>, size: f32) {
    icon_or(ui, view, path, size, icon::PACKAGE);
}

/// The icon file at `path`, or `glyph` on a plain tile.
pub fn icon_or(ui: &Ui, view: &mut AppsView, path: Option<&str>, size: f32, glyph: Icon) {
    if let Some(t) = path.and_then(|p| view.texture(ui, p)) {
        ui.image(t, px(size), px(size));
        return;
    }
    let l = L::new()
        .w(px(size))
        .h(px(size))
        .bg(color::ACCENT_SUBTLE)
        .radius(size * 0.25)
        .align(Align::Center)
        .justify(Justify::Center);
    ui.column(l, |ui| ui.icon(glyph, size * 0.5, color::ACCENT));
}

/// The installed app an update belongs to (same source, same package or app ID), for its icon and its name. Tools
/// from uv, npm, cargo and the like, and libraries, have no app: None.
pub fn app_for_update<'a>(apps: Option<&'a Apps>, plugin: &str, id: &str) -> Option<&'a AppRow> {
    let (source, package) = match plugin {
        "system" | "pacman" | "lpf" => ("system", id),
        // "com.stremio.Stremio//stable": the app ID without its branch.
        "flatpak" => ("flatpak", id.split("//").next().unwrap_or(id)),
        "snap" => ("snap", id),
        "github-release" => ("penjing", id),
        _ => return None,
    };
    apps?.apps.iter().find(|a| a.source == source && a.package == package)
}

/// The plain glyph for an update with no app icon: a terminal for developer tools, a package for the rest.
pub fn update_glyph(plugin: &str) -> Icon {
    match plugin {
        "uv" | "pipx" | "npm" | "pnpm" | "bun" | "cargo" | "brew" | "self-update" => icon::SQUARE_TERMINAL,
        "fwupd" => icon::ZAP,
        _ => icon::PACKAGE,
    }
}

/// Matches the search text against the name, the package or app id and the source, ignoring case.
pub fn matches(row: &AppRow, q: &str) -> bool {
    found(q, &[row.name.as_str(), row.package.as_str(), source_label(row)])
}

/// The orders the list can take. Usage comes from GNOME; elsewhere those two keep the name order.
pub const SORTS: [&str; 5] = ["Name", "Biggest first", "Most used", "Last used", "Newest first"];

/// Puts `rows` in the order `SORTS[sort]` names; ties, and apps with nothing to go by, by name.
pub fn sort_rows(rows: &mut [&AppRow], sort: usize) {
    let key = |r: &AppRow| -> f64 {
        match sort {
            1 => r.bytes.unwrap_or(-1.0),
            2 => r.usage.unwrap_or(-1.0),
            3 => r.used.unwrap_or(-1.0),
            4 => r.installed.unwrap_or(-1.0),
            _ => 0.0,
        }
    };
    rows.sort_by(|a, b| key(b).total_cmp(&key(a)).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
}

/// Where it comes from, then what the chosen order goes by: "Flatpak", "System package" and "used today". Each
/// phrase stays whole: a narrow window moves "used 6 days ago" to the next line, it does not break it.
fn row_sub(r: &AppRow, sort: usize) -> Vec<String> {
    let mut parts = vec![source_label(r).to_string()];
    match sort {
        2 | 3 => parts.push(r.used.map_or_else(|| "no use recorded".into(), |u| format!("used {}", ago(u)))),
        4 => {
            if let Some(t) = r.installed {
                parts.push(format!("installed or updated {}", ago(t)));
            }
        }
        _ => {
            if let Some(u) = r.used {
                parts.push(format!("used {}", ago(u)));
            }
        }
    }
    parts
}

/// The app that the package `id` builds, by its name in the list.
fn built_by<'a>(apps: &'a Apps, id: &'a str) -> Option<&'a str> {
    let app = id.strip_prefix("system:").and_then(ask::builder_of)?;
    Some(apps.apps.iter().find(|a| a.source == "system" && a.package == app).map_or(app, |a| a.name.trim()))
}

/// lpf's builders look like a second copy of their app: what they are.
fn lpf_label(apps: &Apps, id: &str) -> Option<String> {
    if id == "system:lpf" {
        return Some("builds apps on this computer".into());
    }
    built_by(apps, id).map(|app| format!("only the builder of {app}, it brings its updates"))
}

/// Before a builder or what it built is uninstalled: the other one stays.
fn lpf_note(apps: &Apps, id: &str) -> Option<String> {
    if let Some(app) = built_by(apps, id) {
        return Some(format!("{app} stays installed, but gets no more updates."));
    }
    let builder = format!("lpf-{}", id.strip_prefix("system:")?);
    let there = apps.apps.iter().any(|a| a.source == "system" && a.package == builder);
    there.then(|| format!("Its builder stays. Uninstall {builder} too if you do not want this app any more."))
}

/// The app's name, then its phrases on one line, or on more when they do not fit, each phrase whole.
fn row_title(ui: &Ui, name: &str, parts: &[String]) {
    ui.column(L::new().w(FILL).gap(3.0), |ui| {
        ui.text(name, T::new().font(Font::MEDIUM).nowrap(true));
        ui.row(L::new().w(FILL).wrap(true).gap(6.0), |ui| {
            for (k, p) in parts.iter().enumerate() {
                let t = if k + 1 < parts.len() { format!("{p}  ·") } else { p.clone() };
                ui.text(&t, T::new().size(12.5).color(color::TEXT_SECONDARY).nowrap(true));
            }
        });
    });
}

pub fn page(ui: &Ui, d: &Data, v: &mut View) {
    let edge = v.edge;
    v.apps.begin_frame();
    // First time here: ask. A reload after a removal comes from the job ending.
    if d.apps.data.is_none() && !d.apps.busy() && d.apps.err.is_empty() {
        v.read(ReadKind::Apps);
    }
    // For screenshots: PENJING_CUI_UNINSTALL=ID opens that app's dialog.
    if !v.apps.env_done && d.apps.data.is_some() {
        v.apps.env_done = true;
        if let Some(id) = std::env::var("PENJING_CUI_UNINSTALL").ok().filter(|s| !s.is_empty())
            && let Some(row) = d.apps.data.as_ref().and_then(|a| a.apps.iter().find(|r| r.id == id))
        {
            begin(v, row);
        }
    }
    ui.row(L::new().w(FILL).gap(10.0).align(Align::Center), |ui| {
        let sub = match &d.apps.data {
            _ if v.apps.tab == 1 => "Pick an app, and Penjing installs it from its maker.".into(),
            _ if v.apps.tab == 2 => "Everything your system is made of, not only the apps.".into(),
            Some(a) => format!("{} apps with a launcher.", a.apps.len()),
            None => "The apps you have, and Uninstall.".into(),
        };
        title_block(ui, "Apps", &sub);
        ui.segmented("apps-tab", &["Installed", "Get apps", "Packages"], None, &mut v.apps.tab, false);
        if ui.icon_button(
            icon::REFRESH_CW,
            B::new().tooltip("Look again").loading(d.apps.busy() || d.get.busy() || d.packages.busy()),
        ) {
            match v.apps.tab {
                1 => v.read(ReadKind::Get),
                2 => v.read(ReadKind::Packages),
                _ => {}
            }
            v.read(ReadKind::Apps);
            v.read(ReadKind::Suggestions);
        }
    });
    match v.apps.tab {
        1 => return crate::get::page(ui, d, v),
        2 => return crate::packages::page(ui, d, v),
        _ => {}
    }
    // The list is a small local file: look again every 20 seconds while Apps is open.
    if ui.time() - v.apps.suggestions_at > 20.0 && !d.suggestions.busy() {
        v.apps.suggestions_at = ui.time();
        v.read(ReadKind::Suggestions);
    }
    ui.request_wakeup(20.0);
    if let Some(s) = d.suggestions.data.as_ref().filter(|s| !s.suggestions.is_empty()) {
        for (k, sg) in s.suggestions.iter().enumerate() {
            ui.id_scope(1000 + k, |ui| suggestion(ui, d, v, sg));
        }
    }
    let Some(apps) = &d.apps.data else {
        if !d.apps.err.is_empty() {
            ui.alert("Could not list the apps", &d.apps.err, Tone::Danger);
        } else {
            glass(ui, edge, L::new().w(FILL).pad(24.0).gap(14.0), |ui| {
                for w in [70.0, 55.0, 62.0, 48.0] {
                    ui.skeleton(pct(w), 14.0);
                }
            });
        }
        return;
    };
    ui.row(L::new().w(FILL).gap(10.0).align(Align::Center), |ui| {
        ui.column(L::new().w(FILL), |ui| {
            crate::pages::search_field(ui, v.find, "apps", &mut v.apps.search, "Search apps");
        });
        if ui.select("apps-sort", &SORTS, &mut v.apps.sort, Some(150.0)) {
            crate::look::save_sort("apps_sort", v.apps.sort);
        }
    });
    let q = v.apps.search.text();
    let mut shown: Vec<&AppRow> = apps.apps.iter().filter(|r| matches(r, &q)).collect();
    sort_rows(&mut shown, v.apps.sort);
    if shown.is_empty() {
        ui.column(L::new().w(FILL).pad_x(4.0), |ui| {
            let msg = if apps.apps.is_empty() {
                "No apps with a launcher found.".to_string()
            } else {
                format!("No app matches \"{}\".", q.trim())
            };
            ui.text(&msg, T::new().color(color::TEXT_SECONDARY));
        });
        return;
    }
    panel(ui, edge, |ui| {
        for (k, r) in shown.iter().enumerate() {
            ui.id_scope(k, |ui| {
                if k > 0 {
                    row_sep(ui);
                }
                row(ui, d, v, r);
            });
        }
    });
    if v.apps.pending_icons() {
        ui.request_wakeup(0.05); // more icons to load: next frame
    }
}

/// Who suggested it, in the card's badge.
fn by_whom(by: &str) -> &'static str {
    match by {
        "agent" => "Suggested by your agent",
        _ => "Suggested from the command line",
    }
}

/// One suggestion: what it is, where it would come from and who publishes it, then Dismiss or Install. Everything
/// shown comes from the engine's own look at the link; the agent gives the link and nothing else.
fn suggestion(ui: &Ui, d: &Data, v: &mut View, s: &Suggestion) {
    let edge = v.edge;
    glass(ui, edge, L::new().w(FILL).pad(20.0).gap(10.0), |ui| {
        ui.row(L::new().w(FILL).gap(12.0).align(Align::Center), |ui| {
            icon_or(ui, &mut v.apps, None, 40.0, icon::SPARKLES);
            ui.column(L::new().w(FILL).gap(3.0), |ui| {
                ui.text(&visible(&s.name), T::new().font(Font::MEDIUM).size(17.0));
                ui.text(
                    &format!("{} {}", by_whom(&s.by), ago(s.unix)),
                    T::new().size(12.5).color(color::TEXT_SECONDARY),
                );
            });
            if s.kind == "repository" {
                ui.badge(
                    "Official signed repository",
                    Some(icon::CIRCLE_CHECK),
                    crate::cui::ControlSize::Sm,
                    Tone::Neutral,
                );
            }
        });
        crate::add::field(ui, "Link", &visible(&s.link), false);
        crate::add::field(ui, "Updates from", &visible(&s.source), false);
        crate::add::field(ui, "Published by", &visible(&s.owner), false);
        for n in &s.notes {
            ui.text(&visible(n), T::new().size(12.5).color(color::TEXT_SECONDARY));
        }
        let warn = if s.kind == "repository" {
            "Penjing knows this vendor and checks its signing key. Install it only if you want this app."
        } else {
            "Penjing has not checked who made this app. Install it only if you know and trust the publisher."
        };
        ui.text(warn, T::new().size(12.5).color(color::TEXT_SECONDARY));
        if s.installed {
            ui.text(
                "It is installed already: Penjing would keep it up to date.",
                T::new().size(12.5).color(color::TEXT_SECONDARY),
            );
        }
        let busy = d.job_busy();
        let dismissing = d.act_running(Act::Dismiss, Some(&s.id));
        ui.row(L::new().w(FILL).gap(10.0).align(Align::Center).justify(Justify::End), |ui| {
            if s.owner_link.starts_with("https://")
                && ui
                    .button("See the publisher", B::new().variant(Variant::Ghost).sm().tooltip(&visible(&s.owner_link)))
            {
                v.q.push(crate::Cmd::MoreInfo { appstream: None, homepage: Some(s.owner_link.clone()) });
            }
            ui.spacer();
            if ui.button("Dismiss", B::new().sm().loading(dismissing).disabled(busy)) && !dismissing && safe_arg(&s.id)
            {
                v.act(Act::Dismiss, &s.id, &s.name, argv(&["suggestions", "dismiss", &s.id]));
            }
            let label = if s.installed { "Keep it updated" } else { "Install" };
            if ui.button(label, B::new().sm().variant(Variant::Primary).icon(icon::DOWNLOAD).disabled(busy))
                && safe_arg(&s.id)
            {
                let (name, source, owner) = (visible(&s.name), visible(&s.source), visible(&s.owner));
                v.ask(
                    Confirm::Suggested { id: s.id.clone(), name: name.clone() },
                    ask::suggested(&name, &source, &owner, s.installed, s.kind == "repository"),
                );
            }
        });
    });
}

fn row(ui: &Ui, d: &Data, v: &mut View, r: &AppRow) {
    ui.row(L::new().w(FILL).pad_x(20.0).pad_y(10.0).gap(14.0).align(Align::Center), |ui| {
        app_icon(ui, &mut v.apps, r.icon.as_deref(), 40.0);
        let mut sub = row_sub(r, v.apps.sort);
        sub.extend(d.apps.data.as_ref().and_then(|a| lpf_label(a, &r.id)));
        row_title(ui, r.name.trim(), &sub);
        if let Some(b) = r.bytes {
            ui.text(&human(b), T::new().size(13.0).color(color::TEXT_SECONDARY).tabular(true).nowrap(true));
        }
        if let Some(back) = &r.back {
            let (name, version) = (visible(&r.name), visible(back));
            let tip = format!("Back to {version}, the version before its last update");
            if ui.button("Go back", B::new().sm().tooltip(&tip).disabled(d.job_busy())) && safe_arg(&r.id) {
                let words = ask::go_back(&name, &version);
                v.ask(Confirm::GoBack { id: r.id.clone(), name, version }, words);
            }
        }
        if ui.button("Uninstall", B::new().sm().disabled(d.job_busy())) && safe_arg(&r.id) {
            begin(v, r);
        }
    });
}

/// Opens the dialog for an app and asks the engine what removing it would do.
pub(crate) fn begin(v: &mut View, r: &AppRow) {
    ask_uninstall(v, r.id.clone(), r.name.clone());
}

/// Opens the uninstall dialog for an id the engine knows: an app of the list, or `system:NAME`, any package.
pub(crate) fn ask_uninstall(v: &mut View, id: String, name: String) {
    v.apps.target = Some(Target { id, name: name.trim().to_string() });
    v.apps.open = true;
    v.apps.ticks.clear();
    v.apps.ticks_for.clear();
    v.read(ReadKind::Plan);
}

/// The engine's plan for the app in the dialog, when it is the one asked for.
fn plan_for<'a>(d: &'a Data, id: &str) -> Option<&'a Plan> {
    d.plan.data.as_ref().filter(|p| p.id == id)
}

/// Why there is no plan for this app. The error of the app looked at before is not it.
fn plan_error<'a>(d: &'a Data, id: &str) -> Option<&'a str> {
    (d.plan_for == id && !d.plan.busy()).then_some(d.plan.err.as_str()).filter(|e| !e.is_empty())
}

/// What to say about how the app itself is removed, and about the Trash.
pub fn how_lines(p: &Plan) -> Vec<&'static str> {
    let mut v = vec![];
    match p.how.as_str() {
        "trash" => {}
        _ if p.password => v.push("The app is removed with your system's password dialog."),
        _ => v.push("The app is removed by its own installer, with no password."),
    }
    if p.how == "trash" || !p.leftovers.is_empty() || p.removes.iter().any(|i| i.role == "file") {
        v.push("Files go to the Trash: you can restore them.");
    }
    if p.leftovers.iter().any(|l| !l.ticked) {
        v.push("Your own data in it (profiles, messages, a library) is not ticked: tick it to remove it too.");
    }
    v
}

pub fn dialog(ui: &Ui, d: &Data, v: &mut View) {
    let Some(t) = v.apps.target.as_ref().map(|t| (t.id.clone(), t.name.clone())) else { return };
    let (id, name) = t;
    // The plan for this app is asked for until it is here (a read for another app may still be running).
    let failed = plan_error(d, &id);
    if v.apps.open && plan_for(d, &id).is_none() && !d.plan.busy() && failed.is_none() {
        v.read(ReadKind::Plan);
    }
    let plan = plan_for(d, &id).cloned();
    if let Some(p) = &plan
        && v.apps.ticks_for != id
    {
        v.apps.ticks = p.leftovers.iter().map(|l| l.ticked).collect();
        v.apps.ticks_for = id.clone();
    }
    let edge = v.edge;
    let mut open = v.apps.open;
    let (mut go, mut close) = (false, false);
    let was_open = v.apps.open;
    let title = format!("Remove {}?", label(&name));
    ui.dialog(&title, &mut open, None, 560.0, |ui| {
        match &plan {
            None if failed.is_some() => {
                ui.alert("Could not look at what removing it takes", failed.unwrap_or(""), Tone::Danger);
            }
            None => glass(ui, edge, L::new().w(FILL).pad(18.0).gap(12.0), |ui| {
                ui.text("Looking at what removing it takes ...", T::new().color(color::TEXT_SECONDARY));
                ui.skeleton(pct(70.0), 12.0);
                ui.skeleton(pct(50.0), 12.0);
            }),
            Some(p) => {
                if let Some(why) = &p.refused {
                    ui.alert("Penjing will not remove this", why, Tone::Warning);
                } else {
                    if let Some(note) = d.apps.data.as_ref().and_then(|a| lpf_note(a, &id)) {
                        ui.alert("Built on this computer", &note, Tone::Neutral);
                    }
                    plan_body(ui, v, p, edge);
                }
            }
        }
        ui.dialog_footer(|ui| {
            if ui.button("Cancel", B::new()) {
                close = true;
            }
            let ready = plan.as_ref().is_some_and(|p| p.refused.is_none());
            // Only while it is really open and the plan is here: a click while it fades out does nothing.
            if ui.button(
                "Remove",
                B::new().variant(Variant::Danger).icon(icon::TRASH_2).disabled(!ready || d.job_busy()),
            ) && was_open
                && ready
            {
                go = true;
                close = true;
            }
        });
    });
    v.apps.open = open && !close;
    if go && let Some(p) = &plan {
        let ids: Vec<&str> =
            p.leftovers.iter().zip(&v.apps.ticks).filter(|(_, t)| **t).map(|(l, _)| l.id.as_str()).collect();
        // Each id comes from the plan's rows; one that could be read as an option is not passed.
        if safe_arg(&p.id) && ids.iter().all(|i| safe_arg(i) && !i.contains(',')) {
            let mut args = crate::argv(&["uninstall", &p.id, "-y"]);
            if ids.is_empty() {
                args.push("--keep-leftovers".into());
            } else {
                args.extend(["--leftovers".to_string(), ids.join(",")]);
            }
            v.job(format!("Remove {}", p.name), args, None);
        } else {
            v.toast("Penjing cannot pass that name safely, so nothing was removed.");
        }
    }
}

fn plan_body(ui: &Ui, v: &mut View, p: &Plan, edge: Color) {
    ui.column(L::new().w(FILL).gap(14.0), |ui| {
        ui.column(L::new().w(FILL).gap(6.0), |ui| {
            ui.text("The app and anything removed with it", T::new().font(Font::MEDIUM));
            crate::pages::inset(ui, edge, L::new().w(FILL).pad(12.0).gap(6.0), |ui| {
                for i in &p.removes {
                    ui.row(L::new().w(FILL).gap(8.0).align(Align::Center), |ui| {
                        ui.text(&i.name, T::new().size(13.5).nowrap(true));
                        if i.role == "unused" {
                            ui.text(
                                "not used by anything else",
                                T::new().size(12.0).color(color::TEXT_MUTED).nowrap(true),
                            );
                        }
                        ui.spacer();
                        if let Some(b) = i.bytes {
                            ui.text(
                                &human(b),
                                T::new().size(12.5).color(color::TEXT_SECONDARY).tabular(true).nowrap(true),
                            );
                        }
                    });
                }
            });
        });
        ui.column(L::new().w(FILL).gap(6.0), |ui| {
            ui.text("Files it leaves behind", T::new().font(Font::MEDIUM));
            if p.leftovers.is_empty() {
                ui.text("None that Penjing can name for certain.", T::new().size(13.0).color(color::TEXT_SECONDARY));
            } else {
                let h = (p.leftovers.len() as f32 * 52.0).min(168.0);
                v.apps.ticks.resize(p.leftovers.len(), false);
                ui.scroll("apps-left", px(h), 0.0, |ui| {
                    for (k, l) in p.leftovers.iter().enumerate() {
                        ui.id_scope(k, |ui| {
                            let desc = format!("{}, {}", l.label, human(l.bytes));
                            ui.checkbox(&format!("~/{}###left", label(&l.id)), &mut v.apps.ticks[k], Some(&desc));
                        });
                    }
                });
            }
        });
        ui.column(L::new().w(FILL).gap(3.0), |ui| {
            for line in how_lines(p) {
                ui.text(line, T::new().size(13.0).color(color::TEXT_SECONDARY));
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &str, package: &str, source: &str) -> AppRow {
        AppRow {
            id: format!("{source}:{package}"),
            name: name.into(),
            source: source.into(),
            package: package.into(),
            ..AppRow::default()
        }
    }

    #[test]
    fn the_orders_put_the_right_app_first() {
        let mut a = row("Alpha", "alpha", "system");
        let mut b = row("Beta", "beta", "flatpak");
        let c = row("Gamma", "gamma", "snap");
        a.bytes = Some(10.0);
        b.bytes = Some(99.0);
        b.usage = Some(5.0);
        a.used = Some(2000.0);
        b.used = Some(1000.0);
        b.installed = Some(50.0);
        let mut v = vec![&c, &b, &a];
        sort_rows(&mut v, 0);
        assert_eq!(v.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["Alpha", "Beta", "Gamma"]);
        sort_rows(&mut v, 1);
        assert_eq!(v[0].name, "Beta");
        sort_rows(&mut v, 2);
        assert_eq!(v[0].name, "Beta");
        sort_rows(&mut v, 3);
        assert_eq!(v[0].name, "Alpha");
        sort_rows(&mut v, 4);
        assert_eq!((v[0].name.as_str(), v[2].name.as_str()), ("Beta", "Gamma"));
    }

    #[test]
    fn search_ignores_case_and_looks_at_name_package_and_source() {
        let r = row("Calculator", "gnome-calculator", "system");
        assert!(matches(&r, ""));
        assert!(matches(&r, "  calc "));
        assert!(matches(&r, "GNOME-CALC"));
        assert!(matches(&r, "system"));
        assert!(!matches(&r, "firefox"));
        // Persian names are searched too.
        assert!(matches(&row("ماشین حساب", "org.x.Calc", "flatpak"), "حساب"));
    }

    #[test]
    fn an_update_finds_its_apps_icon() {
        let app = |source: &str, package: &str| AppRow {
            source: source.into(),
            package: package.into(),
            icon: Some(format!("/i/{package}.png")),
            ..AppRow::default()
        };
        let apps = Apps {
            apps: vec![
                app("system", "firefox"),
                app("flatpak", "com.stremio.Stremio"),
                app("penjing", "t3code"),
                app("snap", "spotify"),
            ],
        };
        let a = Some(&apps);
        let icon_for_update = |a, p, i| app_for_update(a, p, i).and_then(|r| r.icon.as_deref());
        assert_eq!(icon_for_update(a, "system", "firefox"), Some("/i/firefox.png"));
        assert_eq!(icon_for_update(a, "flatpak", "com.stremio.Stremio//stable"), Some("/i/com.stremio.Stremio.png"));
        assert_eq!(icon_for_update(a, "github-release", "t3code"), Some("/i/t3code.png"));
        assert_eq!(icon_for_update(a, "snap", "spotify"), Some("/i/spotify.png"));
        // Same name, other source: not its app. Tools and libraries: none.
        assert_eq!(icon_for_update(a, "flatpak", "firefox"), None);
        assert_eq!(icon_for_update(a, "system", "mesa-dri-drivers"), None);
        assert_eq!(icon_for_update(a, "uv", "ruff"), None);
        assert_eq!(icon_for_update(None, "system", "firefox"), None);
    }

    #[test]
    fn the_dialog_says_how_the_app_goes() {
        let mut p = Plan { how: "packagekit".into(), password: true, ..Plan::default() };
        assert_eq!(how_lines(&p), ["The app is removed with your system's password dialog."]);
        p.leftovers.push(crate::model::apps::Leftover { ticked: true, ..crate::model::apps::Leftover::default() });
        assert_eq!(
            how_lines(&p),
            ["The app is removed with your system's password dialog.", "Files go to the Trash: you can restore them."]
        );
        // The app's data is offered unticked, and the dialog says so.
        p.leftovers.push(crate::model::apps::Leftover::default());
        assert_eq!(
            how_lines(&p).last(),
            Some(&"Your own data in it (profiles, messages, a library) is not ticked: tick it to remove it too.")
        );
        let t = Plan { how: "trash".into(), ..Plan::default() };
        assert_eq!(how_lines(&t), ["Files go to the Trash: you can restore them."]);
    }

    #[test]
    fn a_builder_is_named_as_one_and_each_says_what_stays() {
        let apps = Apps {
            apps: vec![
                row("Spotify", "spotify-client", "system"),
                row("lpf spotify-client", "lpf-spotify-client", "system"),
            ],
            ..Default::default()
        };
        let label = lpf_label(&apps, "system:lpf-spotify-client").unwrap();
        assert_eq!(label, "only the builder of Spotify, it brings its updates");
        assert!(lpf_label(&apps, "system:spotify-client").is_none());
        assert!(lpf_note(&apps, "system:lpf-spotify-client").unwrap().starts_with("Spotify stays"));
        assert!(lpf_note(&apps, "system:spotify-client").unwrap().contains("Uninstall lpf-spotify-client too"));
        assert!(lpf_note(&apps, "flatpak:com.spotify.Client").is_none() && lpf_note(&apps, "system:gimp").is_none());
    }
}
