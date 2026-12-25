//! Apps, "Packages": every package of the system (`penjing packages --json`), which of them you chose, which have no
//! source any more, and a search in the system's repositories. Install and Uninstall ask first; Uninstall is the dialog of
//! the Installed list, with the same plan and the same refusals.

use crate::cui::{Align, B, ControlSize, FILL, Font, L, T, TextBuf, Tone, Ui, Variant, color, icon, pct};
use crate::model::{b, on, os, s, v as list};
use crate::pages::{glass, panel, secondary};
use crate::util::{human, safe_arg, visible};
use crate::{Confirm, Data, ReadKind, View, ask};
use serde::Deserialize;

/// Rows drawn at first, and with each "Show more": a system has thousands.
const STEP: usize = 60;
const FILTERS: [&str; 3] = ["You installed", "Everything", "No source"];

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Packages {
    #[serde(deserialize_with = "list")]
    pub packages: Vec<Package>,
    /// Whether a package can go back to an older version here (dnf and apt).
    #[serde(deserialize_with = "b")]
    pub older: bool,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Found {
    #[serde(deserialize_with = "list")]
    pub found: Vec<Package>,
    #[serde(deserialize_with = "b")]
    pub more: bool,
}

/// One package, installed or found: the fields the other kind lacks stay empty.
#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Package {
    #[serde(deserialize_with = "s")]
    pub name: String,
    #[serde(deserialize_with = "s")]
    pub version: String,
    #[serde(deserialize_with = "s")]
    pub summary: String,
    #[serde(deserialize_with = "on")]
    pub bytes: Option<f64>,
    #[serde(deserialize_with = "os")]
    pub source: Option<String>,
    #[serde(deserialize_with = "b")]
    pub chosen: bool,
    #[serde(deserialize_with = "b")]
    pub orphan: bool,
    /// Found: the version installed here.
    #[serde(deserialize_with = "os")]
    pub have: Option<String>,
}

pub struct PackagesView {
    pub search: TextBuf,
    /// The words the repositories are searched for.
    pub asked: String,
    filter: usize,
    most: usize,
}

impl PackagesView {
    pub fn new() -> Self {
        Self { search: TextBuf::new(100), asked: String::new(), filter: 0, most: STEP }
    }
}

/// What the list shows: the filter's packages, or with words in the search field all that have every word.
fn shown<'a>(all: &'a [Package], filter: usize, q: &str) -> Vec<&'a Package> {
    let q = q.to_lowercase();
    let words: Vec<&str> = q.split_whitespace().collect();
    let fits = |p: &Package| {
        if words.is_empty() {
            return match filter {
                0 => p.chosen,
                2 => p.orphan,
                _ => true,
            };
        }
        let text = format!("{} {}", p.name, p.summary).to_lowercase();
        words.iter().all(|w| text.contains(w))
    };
    let mut out: Vec<&Package> = all.iter().filter(|p| fits(p)).collect();
    if let Some(first) = words.first() {
        out.sort_by_key(|p| (p.name.to_lowercase() != q.trim(), !p.name.to_lowercase().starts_with(first)));
    }
    out
}

/// "1.4.7 · from fedora · 1.7 MB": what is known of it, in one line.
fn facts(p: &Package) -> String {
    let mut parts = vec![];
    if !p.version.is_empty() {
        parts.push(visible(&p.version));
    }
    match &p.source {
        Some(f) if f == "a file" => parts.push("from a file".into()),
        // COPR's ids are long: "copr:copr.fedorainfracloud.org:OWNER:PROJECT".
        Some(f) => parts.push(format!("from {}", visible(&f.replace("copr:copr.fedorainfracloud.org:", "COPR ")))),
        None => {}
    }
    if let Some(n) = p.bytes.filter(|n| *n > 0.0) {
        parts.push(human(n));
    }
    parts.join("  ·  ")
}

pub fn page(ui: &Ui, d: &Data, v: &mut View) {
    if d.packages.data.is_none() && !d.packages.busy() && d.packages.err.is_empty() {
        v.read(ReadKind::Packages);
    }
    let Some(all) = &d.packages.data else {
        if d.packages.err.is_empty() {
            glass(ui, v.edge, L::new().w(FILL).pad(24.0).gap(14.0), |ui| {
                for w in [70.0, 55.0, 62.0, 48.0] {
                    ui.skeleton(pct(w), 14.0);
                }
            });
        } else {
            ui.alert("Could not list the packages", &d.packages.err, Tone::Danger);
        }
        return;
    };
    let before = v.packages.search.text();
    ui.row(L::new().w(FILL).gap(10.0).align(Align::Center), |ui| {
        ui.column(L::new().w(FILL), |ui| {
            crate::pages::search_field(ui, v.find, "packages", &mut v.packages.search, "Search packages");
        });
        if ui.select("packages-filter", &FILTERS, &mut v.packages.filter, Some(170.0)) {
            v.packages.most = STEP;
        }
    });
    let text = v.packages.search.text();
    let q = text.trim();
    if before != text {
        v.packages.most = STEP;
    }
    let rows = shown(&all.packages, v.packages.filter, q);
    let what = match (q.is_empty(), v.packages.filter) {
        (false, _) => format!("{} installed with these words.", rows.len()),
        (true, 0) => {
            format!("{} of {} packages were installed by you, the rest came with them.", rows.len(), all.packages.len())
        }
        (true, 2) if rows.is_empty() => "Every package has a source that updates it.".into(),
        (true, 2) => "No source that is on has these, so nothing updates them.".into(),
        _ => format!("{} packages.", rows.len()),
    };
    secondary(ui, &what);
    if !rows.is_empty() {
        installed(ui, d, v, &rows, all.older);
    }
    if q.chars().count() >= 2 {
        ui.id_scope(9000, |ui| in_sources(ui, d, v, q));
    }
}

fn installed(ui: &Ui, d: &Data, v: &mut View, rows: &[&Package], older: bool) {
    panel(ui, v.edge, |ui| {
        for (k, p) in rows.iter().take(v.packages.most).enumerate() {
            ui.id_scope(k, |ui| {
                if k > 0 {
                    ui.column(L::new().w(FILL).pad_x(20.0), Ui::separator);
                }
                line(ui, p, |ui| {
                    if p.orphan {
                        ui.badge("No source", Some(icon::TRIANGLE_ALERT), ControlSize::Sm, Tone::Warning);
                    }
                    let b = B::new().sm().variant(Variant::Ghost).disabled(d.job_busy());
                    if older && ui.icon_button(icon::CLOCK, b.tooltip("Older versions")) && safe_arg(&p.name) {
                        crate::older::begin(v, &p.name);
                    }
                    if ui.button("Uninstall", b) && safe_arg(&p.name) {
                        crate::apps::ask_uninstall(v, format!("system:{}", p.name), p.name.clone());
                    }
                });
            });
        }
        if rows.len() > v.packages.most {
            ui.row(L::new().w(FILL).pad(12.0).align(Align::Center), |ui| {
                ui.spacer();
                let left = rows.len() - v.packages.most;
                if ui.button(&format!("Show more ({left} left)###more"), B::new().sm()) {
                    v.packages.most += STEP;
                }
                ui.spacer();
            });
        }
    });
}

/// The search in the repositories: only when asked for, as it takes a second or two.
fn in_sources(ui: &Ui, d: &Data, v: &mut View, q: &str) {
    ui.row(L::new().w(FILL).pad_x(4.0).pad_top(6.0).gap(10.0).align(Align::Center), |ui| {
        ui.column(L::new().w(FILL).gap(2.0), |ui| {
            ui.text("In your system's sources", T::new().font(Font::MEDIUM).size(15.0));
            secondary(ui, "What you could install. Penjing installs nothing until you say so.");
        });
        let b = B::new().icon(icon::SEARCH).loading(d.found.busy());
        if ui.button("Search the sources", b) && !d.found.busy() {
            v.packages.asked = q.to_string();
            v.read(ReadKind::Found);
        }
    });
    if !d.found.err.is_empty() {
        ui.alert("Could not search", &d.found.err, Tone::Danger);
    }
    // An answer for other words is not this one's.
    let Some(found) = d.found.data.as_ref().filter(|_| d.found_for == q) else { return };
    if found.found.is_empty() {
        secondary(ui, &format!("Nothing there for \"{}\".", visible(q)));
        return;
    }
    panel(ui, v.edge, |ui| {
        for (k, p) in found.found.iter().enumerate() {
            ui.id_scope(k, |ui| {
                if k > 0 {
                    ui.column(L::new().w(FILL).pad_x(20.0), Ui::separator);
                }
                line(ui, p, |ui| {
                    if p.have.is_some() {
                        ui.button("Installed", B::new().sm().disabled(true));
                    } else if ui.button("Install", B::new().sm().icon(icon::DOWNLOAD).disabled(d.job_busy()))
                        && safe_arg(&p.name)
                    {
                        let words = ask::get_package(&p.name, p.source.as_deref());
                        v.ask(Confirm::GetPackage { name: p.name.clone() }, words);
                    }
                });
            });
        }
    });
    if found.more {
        secondary(ui, "There are more. Add a word to find fewer.");
    }
}

/// A package's name, what it is, its facts, and its buttons.
fn line(ui: &Ui, p: &Package, buttons: impl FnOnce(&Ui)) {
    ui.row(L::new().w(FILL).pad_x(20.0).pad_y(10.0).gap(12.0).align(Align::Center), |ui| {
        ui.column(L::new().w(FILL).gap(2.0), |ui| {
            ui.text(&visible(&p.name), T::new().font(Font::MEDIUM));
            if !p.summary.is_empty() {
                ui.text(&visible(&p.summary), T::new().size(13.0).color(color::TEXT_SECONDARY));
            }
            ui.text(&facts(p), T::new().size(12.0).color(color::TEXT_MUTED));
        });
        buttons(ui);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Vec<Package> {
        let a: Packages = serde_json::from_str(
            r#"{"packages":[{"name":"btop","summary":"Resource monitor","chosen":true,"version":"1.4","bytes":2000000,"source":"fedora"},
                {"name":"libfoo","summary":"Used by btop","chosen":false,"bytes":null,"source":null},
                {"name":"scrcpy","summary":"Android on your screen","chosen":true,"orphan":true,"version":"5.1",
                 "source":"copr:copr.fedorainfracloud.org:zeno:scrcpy"}]}"#,
        )
        .unwrap();
        a.packages
    }

    #[test]
    fn the_filter_is_for_the_list_and_a_search_looks_at_everything() {
        let a = all();
        let names = |filter, q: &str| shown(&a, filter, q).iter().map(|p| p.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(0, ""), ["btop", "scrcpy"]);
        assert_eq!(names(1, " ").len(), 3);
        assert_eq!(names(2, ""), ["scrcpy"]);
        assert_eq!(names(0, "BTOP"), ["btop", "libfoo"], "the name itself comes first");
        assert_eq!(names(2, "android screen"), ["scrcpy"]);
        assert!(names(1, "nothing").is_empty());
    }

    #[test]
    fn facts_leave_out_what_is_not_known() {
        let a = all();
        assert_eq!(facts(&a[0]), format!("1.4  ·  from fedora  ·  {}", human(2_000_000.0)));
        assert_eq!(facts(&a[1]), "");
        assert_eq!(facts(&a[2]), "5.1  ·  from COPR zeno:scrcpy");
    }
}
