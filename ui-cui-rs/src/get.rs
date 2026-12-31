//! Apps, "Get apps": the engine's list of apps that their own makers publish (`penjing get --json`), by kind, each with
//! an Install button. Install asks first, then runs `penjing get ID -y` as a job with the live log. What an app is and
//! where it comes from are the engine's words; this only shows them.

use crate::cui::{Align, B, FILL, Font, L, T, TextBuf, Ui, Variant, color, icon, pct};
use crate::model::{b, os, s, v as list};
use crate::pages::{glass, panel, secondary};
use crate::util::{safe_arg, visible};
use crate::{Cmd, Confirm, Data, ReadKind, View, ask};
use serde::Deserialize;

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Catalogue {
    #[serde(deserialize_with = "list")]
    pub apps: Vec<Entry>,
    /// Pictures `penjing logos` would fetch.
    pub logos_missing: u32,
}

/// `penjing logos --json`
#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Logos {
    pub fetched: u32,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Entry {
    #[serde(deserialize_with = "s")]
    pub id: String,
    #[serde(deserialize_with = "s")]
    pub name: String,
    #[serde(deserialize_with = "s")]
    pub category: String,
    #[serde(deserialize_with = "s")]
    pub about: String,
    #[serde(deserialize_with = "s")]
    pub by: String,
    #[serde(deserialize_with = "s")]
    pub page: String,
    #[serde(deserialize_with = "b")]
    pub open_source: bool,
    /// flathub or repository
    #[serde(deserialize_with = "s")]
    pub way: String,
    #[serde(deserialize_with = "b")]
    pub available: bool,
    /// Why it cannot be installed here.
    #[serde(deserialize_with = "s")]
    pub why: String,
    /// It is here already: "as a Flatpak".
    #[serde(deserialize_with = "os")]
    pub installed: Option<String>,
    #[serde(deserialize_with = "os")]
    pub icon: Option<String>,
}

pub struct GetView {
    pub search: TextBuf,
    /// 0: all kinds, else the kind at that place in `kinds`.
    kind: usize,
}

impl GetView {
    pub fn new() -> Self {
        Self { search: TextBuf::new(200), kind: 0 }
    }
}

/// The kinds in the engine's order.
fn kinds(apps: &[Entry]) -> Vec<&str> {
    let mut out: Vec<&str> = vec![];
    for a in apps {
        if !out.contains(&a.category.as_str()) {
            out.push(&a.category);
        }
    }
    out
}

fn matches(a: &Entry, q: &str) -> bool {
    let q = q.trim().to_lowercase();
    [&a.name, &a.about, &a.by, &a.category].iter().any(|t| t.to_lowercase().contains(&q))
}

/// "by Mozilla · from its own signed repository · open source"
fn origin(a: &Entry) -> String {
    let mut parts = vec![format!("by {}", visible(&a.by))];
    match a.way.as_str() {
        "flathub" => parts.push("from Flathub, verified".into()),
        "repository" => parts.push("from its maker's signed repository".into()),
        "releases" => parts.push("from its maker's releases".into()),
        "npm" => parts.push("from its maker's package on npm".into()),
        "page" => parts.push("installed with its maker's own script".into()),
        _ => {}
    }
    if a.open_source {
        parts.push("open source".into());
    }
    parts.join(" · ")
}

pub fn page(ui: &Ui, d: &Data, v: &mut View) {
    let edge = v.edge;
    if d.get.data.is_none() && !d.get.busy() && d.get.err.is_empty() {
        v.read(ReadKind::Get);
    }
    let Some(all) = &d.get.data else {
        if d.get.err.is_empty() {
            glass(ui, edge, L::new().w(FILL).pad(24.0).gap(14.0), |ui| {
                for w in [70.0, 55.0, 62.0, 48.0] {
                    ui.skeleton(pct(w), 14.0);
                }
            });
        } else {
            ui.alert("Could not read the list of apps", &d.get.err, crate::cui::Tone::Danger);
        }
        return;
    };
    let kinds = kinds(&all.apps);
    ui.row(L::new().w(FILL).gap(10.0).align(Align::Center), |ui| {
        ui.column(L::new().w(FILL), |ui| {
            crate::pages::search_field(ui, v.find, "get", &mut v.get.search, "Search apps to install");
        });
        let mut names = vec!["All kinds"];
        names.extend(&kinds);
        ui.select("get-kind", &names, &mut v.get.kind, Some(230.0));
    });
    secondary(ui, "Every app here is published by its own maker. Penjing installs nothing until you say so.");
    let q = v.get.search.text();
    let mut any = false;
    for (k, kind) in kinds.iter().enumerate() {
        if v.get.kind != 0 && v.get.kind != k + 1 {
            continue;
        }
        let shown: Vec<&Entry> = all.apps.iter().filter(|a| a.category == *kind && matches(a, &q)).collect();
        if shown.is_empty() {
            continue;
        }
        any = true;
        ui.id_scope(3000 + k, |ui| {
            ui.column(L::new().w(FILL).pad_x(4.0).pad_top(6.0), |ui| {
                ui.text(kind, T::new().font(Font::MEDIUM).size(15.0));
            });
            panel(ui, edge, |ui| {
                for (n, a) in shown.iter().enumerate() {
                    ui.id_scope(n, |ui| {
                        if n > 0 {
                            ui.column(L::new().w(FILL).pad_x(20.0), Ui::separator);
                        }
                        row(ui, d, v, a);
                    });
                }
            });
        });
    }
    if !any {
        secondary(ui, &format!("No app here matches \"{}\". Any other app: + on the Updates page.", visible(q.trim())));
    }
    if v.apps.pending_icons() {
        ui.request_wakeup(0.05); // more icons to load: next frame
    }
}

fn row(ui: &Ui, d: &Data, v: &mut View, a: &Entry) {
    ui.row(L::new().w(FILL).pad_x(20.0).pad_y(10.0).gap(14.0).align(Align::Center), |ui| {
        crate::apps::icon_or(ui, &mut v.apps, a.icon.as_deref(), 40.0, icon::PACKAGE);
        ui.column(L::new().w(FILL).gap(2.0), |ui| {
            ui.text(&visible(&a.name), T::new().font(Font::MEDIUM).size(15.0));
            ui.text(&visible(&a.about), T::new().size(13.0).color(color::TEXT_SECONDARY));
            let sub =
                if a.available || a.installed.is_some() { origin(a) } else { format!("Not here: {}", visible(&a.why)) };
            ui.text(&sub, T::new().size(12.0).color(color::TEXT_MUTED));
        });
        if a.page.starts_with("https://")
            && ui.icon_button(icon::INFO, B::new().sm().variant(Variant::Ghost).tooltip(&visible(&a.page)))
        {
            v.q.push(Cmd::MoreInfo { appstream: None, homepage: Some(a.page.clone()) });
        }
        if let Some(how) = &a.installed {
            ui.button("Installed", B::new().sm().disabled(true).tooltip(&format!("It is here, {how}")));
        } else if a.way == "page" {
            // Penjing runs no installer from the internet: the user reads the maker's page and runs it.
            let tip = "Its maker installs it with a script of its own. Penjing keeps it up to date once it is there.";
            if a.page.starts_with("https://")
                && ui.button("Get it", B::new().sm().icon(icon::EXTERNAL_LINK).tooltip(tip))
            {
                v.q.push(Cmd::MoreInfo { appstream: None, homepage: Some(a.page.clone()) });
            }
        } else if a.available
            && ui.button("Install", B::new().sm().icon(icon::DOWNLOAD).disabled(d.job_busy()))
            && safe_arg(&a.id)
        {
            let name = visible(&a.name);
            let words = ask::get(&name, &visible(&a.by), &a.way);
            v.ask(Confirm::Get { id: a.id.clone(), name }, words);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read() -> Catalogue {
        serde_json::from_str(
            r#"{"apps":[
              {"id":"brave","name":"Brave","category":"Browsers","about":"Blocks ads","by":"Brave Software","way":"repository","available":true,"open_source":true,"installed":null},
              {"id":"signal","name":"Signal","category":"Chat and mail","about":"Private messages","by":"Signal","available":false,"why":"for apt only"},
              {"id":"zen","name":"Zen","category":"Browsers","about":"Calm","by":"Zen Team","way":"flathub","available":true,"installed":"as a Flatpak"}]}"#,
        )
        .unwrap()
    }

    #[test]
    fn the_kinds_keep_the_engines_order_and_come_once() {
        assert_eq!(kinds(&read().apps), ["Browsers", "Chat and mail"]);
    }

    #[test]
    fn a_row_says_who_makes_the_app_and_where_it_comes_from() {
        let c = read();
        assert_eq!(origin(&c.apps[0]), "by Brave Software · from its maker's signed repository · open source");
        assert_eq!(origin(&c.apps[2]), "by Zen Team · from Flathub, verified");
        assert!(c.apps[2].installed.is_some() && c.apps[0].installed.is_none());
    }

    #[test]
    fn search_looks_at_the_name_the_words_and_the_kind() {
        let c = read();
        let found = |q: &str| c.apps.iter().filter(|a| matches(a, q)).count();
        assert_eq!((found("brave"), found(" ADS "), found("browsers"), found(""), found("xyz")), (1, 1, 2, 3, 0));
    }
}
