//! Apps, "Packages": the older versions of a system package its sources still have, and going back to one. First the list
//! (`penjing packages older NAME --json`), then what the chosen one would change (`packages older NAME VERSION --json`, a
//! simulation), and only then the button that does it.

use crate::cui::{Align, B, FILL, Font, L, T, Tone, Ui, Variant, color, icon, pct, px};
use crate::model::{os, s, v as list};
use crate::pages::inset;
use crate::util::{safe_arg, visible};
use crate::{Data, ReadKind, View, argv};
use serde::Deserialize;

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Older {
    #[serde(deserialize_with = "s")]
    pub name: String,
    #[serde(deserialize_with = "s")]
    pub installed: String,
    #[serde(deserialize_with = "list")]
    pub versions: Vec<Version>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Version {
    #[serde(deserialize_with = "s")]
    pub version: String,
    #[serde(deserialize_with = "os")]
    pub source: Option<String>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct BackPlan {
    #[serde(deserialize_with = "list")]
    pub changes: Vec<Change>,
    #[serde(deserialize_with = "os")]
    pub refused: Option<String>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Change {
    #[serde(deserialize_with = "s")]
    pub name: String,
    #[serde(deserialize_with = "s")]
    pub from: String,
    #[serde(deserialize_with = "s")]
    pub to: String,
}

/// What the dialog is about. The answers in `Data` say which question they are for.
#[derive(Default)]
pub struct OlderView {
    pub open: bool,
    pub name: String,
    /// The version chosen; "" while the list is shown.
    pub pick: String,
}

pub fn begin(v: &mut View, name: &str) {
    v.older = OlderView { open: true, name: name.to_string(), pick: String::new() };
    v.read(ReadKind::Older);
}

fn waiting(ui: &Ui, what: &str) {
    ui.text(what, T::new().color(color::TEXT_SECONDARY));
    ui.skeleton(pct(70.0), 12.0);
    ui.skeleton(pct(50.0), 12.0);
}

pub fn dialog(ui: &Ui, d: &Data, v: &mut View) {
    if v.older.name.is_empty() {
        return;
    }
    let (name, pick) = (v.older.name.clone(), v.older.pick.clone());
    let list = d.older.data.as_ref().filter(|_| d.older_for == name);
    let plan = d.back_plan.data.as_ref().filter(|_| d.back_plan_for == (name.clone(), pick.clone()));
    // An answer for another package can still be on its way: then this one is asked for once that has come.
    if v.older.open && pick.is_empty() && d.older_for != name && !d.older.busy() {
        v.read(ReadKind::Older);
    }
    if v.older.open && !pick.is_empty() && d.back_plan_for != (name.clone(), pick.clone()) && !d.back_plan.busy() {
        v.read(ReadKind::BackPlan);
    }
    let was_open = v.older.open;
    let (mut open, mut close, mut go) = (v.older.open, false, false);
    ui.dialog(&format!("Older versions of {}", visible(&name)), &mut open, None, 560.0, |ui| {
        ui.column(L::new().w(FILL).gap(12.0), |ui| {
            if pick.is_empty() {
                match list {
                    Some(o) => versions(ui, v, o),
                    None if !d.older.busy() && !d.older.err.is_empty() => {
                        ui.alert("Penjing cannot go back here", &d.older.err, Tone::Warning);
                    }
                    None => waiting(ui, "Looking for older versions ..."),
                }
            } else {
                match plan {
                    Some(p) => changes(ui, v, p),
                    None if !d.back_plan.busy() && !d.back_plan.err.is_empty() => {
                        ui.alert("Could not look at what it takes", &d.back_plan.err, Tone::Danger);
                    }
                    None => waiting(ui, "Looking at what goes back with it ..."),
                }
            }
        });
        ui.dialog_footer(|ui| {
            if !pick.is_empty() && ui.button("Other versions", B::new().variant(Variant::Ghost)) {
                v.older.pick.clear();
            }
            if ui.button("Cancel", B::new()) {
                close = true;
            }
            let ready = plan.is_some_and(|p| p.refused.is_none() && !p.changes.is_empty());
            // Only while it is really open and the plan is here: a click while it fades out does nothing.
            if !pick.is_empty()
                && ui.button("Go back", B::new().variant(Variant::Primary).disabled(!ready || d.job_busy()))
                && was_open
                && ready
            {
                go = true;
                close = true;
            }
        });
    });
    v.older.open = open && !close;
    if go && safe_arg(&name) && safe_arg(&pick) {
        let note = format!("{name} is back on {pick}. Update all leaves the newer version alone.");
        v.job_with_note(format!("{name}, going back"), argv(&["packages", "go-back", &name, &pick, "-y"]), note);
    }
}

fn versions(ui: &Ui, v: &mut View, o: &Older) {
    let small = T::new().size(13.0).color(color::TEXT_SECONDARY);
    if o.versions.is_empty() {
        ui.text(&format!("You have {}. No source has an older version.", visible(&o.installed)), small);
        return;
    }
    ui.text(&format!("You have {}. Your sources still have these:", visible(&o.installed)), small);
    let edge = v.edge;
    let h = (o.versions.len() as f32 * 52.0 + 8.0).min(270.0);
    inset(ui, edge, L::new().w(FILL).pad(8.0), |ui| {
        ui.scroll("older-versions", px(h), 0.0, |ui| {
            for (k, x) in o.versions.iter().enumerate() {
                ui.id_scope(k, |ui| {
                    ui.row(L::new().w(FILL).pad_x(8.0).pad_y(6.0).gap(10.0).align(Align::Center), |ui| {
                        ui.column(L::new().w(FILL).gap(1.0), |ui| {
                            ui.text(&visible(&x.version), T::new().font(Font::MEDIUM).tabular(true));
                            if let Some(s) = &x.source {
                                ui.text(&format!("from {}", visible(s)), T::new().size(12.0).color(color::TEXT_MUTED));
                            }
                        });
                        if ui.button("Look", B::new().sm().tooltip("What would go back with it"))
                            && safe_arg(&x.version)
                        {
                            v.older.pick.clone_from(&x.version);
                            v.read(ReadKind::BackPlan);
                        }
                    });
                });
            }
        });
    });
}

fn changes(ui: &Ui, v: &mut View, p: &BackPlan) {
    if let Some(why) = &p.refused {
        let mut c = why.chars();
        let first: String = c.next().into_iter().flat_map(char::to_uppercase).collect();
        ui.alert("Penjing will not do this", &format!("{first}{}.", visible(c.as_str())), Tone::Warning);
        return;
    }
    let what = if p.changes.len() == 1 { "This goes back" } else { "These go back together" };
    ui.text(what, T::new().font(Font::MEDIUM));
    let h = (p.changes.len() as f32 * 28.0 + 4.0).min(200.0);
    let edge = v.edge;
    inset(ui, edge, L::new().w(FILL).pad(12.0), |ui| {
        ui.scroll("older-changes", px(h), 0.0, |ui| {
            for c in &p.changes {
                ui.row(L::new().w(FILL).pad_y(4.0).gap(8.0).align(Align::Center), |ui| {
                    ui.text(&visible(&c.name), T::new().size(13.5).nowrap(true));
                    ui.spacer();
                    let t = T::new().size(12.5).tabular(true).nowrap(true);
                    ui.text(&visible(&c.from), t.color(color::TEXT_MUTED));
                    ui.icon(icon::ARROW_RIGHT, 12.0, color::TEXT_MUTED);
                    ui.text(&visible(&c.to), t.color(color::TEXT_SECONDARY));
                });
            }
        });
    });
    for (mark, tone, text) in [
        (
            icon::TRIANGLE_ALERT,
            color::WARNING,
            "An older version can miss security fixes. Go back only while the newer one is broken for you.",
        ),
        (
            icon::INFO,
            color::TEXT_SECONDARY,
            "Update all then leaves the newer version alone, until the next one. Its own Update button takes it again.",
        ),
        (icon::LOCK, color::TEXT_SECONDARY, "Your system asks for your password."),
    ] {
        ui.row(L::new().w(FILL).gap(10.0).align(Align::Start), |ui| {
            ui.column(L::new().pad_top(2.0), |ui| ui.icon(mark, 14.0, tone));
            ui.column(L::new().w(FILL), |ui| ui.text(text, T::new().size(13.0)));
        });
    }
}
