//! Startup: what opens at login and what works in the background.

use crate::cui::{Align, Color, FILL, Icon, L, T, Ui, color, icon};
use crate::pages::blocks::{card_title, panel, refresh, row_text_wrapped, skeletons, title_block};
use crate::util::{base_name, clip_words, safe_arg};
use crate::{Act, Data, ReadKind, View};

pub fn startup(ui: &Ui, d: &Data, v: &mut View) {
    let edge = v.edge;
    let res = d.care.data.as_ref().and_then(|c| c.result("startup"));
    let settings = res.map_or(&[][..], |r| r.settings.as_slice());
    v.startup_on.resize(settings.len(), false);
    ui.row(L::new().w(FILL).gap(10.0).align(Align::Center), |ui| {
        let on = v.startup_on.iter().filter(|b| **b).count();
        let sub = if d.care.data.is_some() {
            format!("{on} of {} start when you log in.", settings.len())
        } else {
            "What starts when you log in.".into()
        };
        title_block(ui, "Startup", &sub);
        if refresh(ui, "Look again", d.care.busy(), false) {
            v.read(ReadKind::Care);
        }
    });
    if d.care.data.is_none() {
        skeletons(ui, edge, 5, |_| 75.0);
        return;
    }
    if settings.is_empty() {
        panel(ui, edge, |ui| {
            let note = res.and_then(|r| r.note.as_deref()).unwrap_or("Nothing starts at login.");
            ui.column(L::new().pad(20.0), |ui| ui.text(note, T::new().color(color::TEXT_SECONDARY)));
        });
        return;
    }
    let job = |s: &crate::model::Setting| s.id.starts_with("job:");
    for (title, desc, jobs) in [
        ("Apps that open", "Off keeps the app installed: it just no longer opens when you log in.", false),
        ("Work in the background", "Off stops it now, and it stays off until you turn it on again.", true),
    ] {
        let rows: Vec<usize> = (0..settings.len()).filter(|&k| job(&settings[k]) == jobs).collect();
        if rows.is_empty() {
            continue;
        }
        panel(ui, edge, |ui| {
            ui.column(L::new().w(FILL).pad_x(20.0).pad_top(18.0).pad_bottom(8.0), |ui| card_title(ui, title, desc));
            for k in rows {
                let s = &settings[k];
                let (sub, sign) = startup_sub(s);
                ui.id_scope(k, |ui| {
                    ui.row(L::new().w(FILL).pad_x(20.0).pad_y(10.0).gap(14.0).align(Align::Center), |ui| {
                        crate::rows::icon_or_tile(ui, &mut v.apps, s.icon.as_deref(), sign, 38.0);
                        row_text_wrapped(
                            ui,
                            &clip_words(if s.name.is_empty() { &s.id } else { &s.name }, 40),
                            &clip_words(&sub, 44),
                        );
                        let busy = d.act_running(Act::Set, Some(&s.id));
                        if ui.switch("##on", &mut v.startup_on[k], busy) {
                            if safe_arg(&s.id) {
                                let val = if v.startup_on[k] { "on" } else { "off" };
                                v.set_value(&s.id, val);
                            } else {
                                v.startup_on[k] = !v.startup_on[k];
                            }
                        }
                    });
                });
            }
            ui.gap(8.0);
        });
    }
}

/// What a startup row does, in plain words, and its sign. The plugin's note names the command or the unit.
pub fn startup_sub(s: &crate::model::Setting) -> (String, (Icon, Color)) {
    use crate::rows::{AMBER, BLUE, SLATE};
    let Some(unit) = s.id.strip_prefix("job:") else {
        // "Command: /usr/bin/slack --startup": the program is enough.
        let t = match s.note.split_once("Command: ") {
            Some((before, c)) => {
                let prog = base_name(c.split_whitespace().next().unwrap_or("").trim_end_matches(')')).to_string();
                let before = before.trim().trim_end_matches('(').trim();
                if before.is_empty() { format!("Starts {prog}") } else { format!("{before}  ·  starts {prog}") }
            }
            None => s.note.clone(),
        };
        return (t, (icon::ROCKET, SLATE));
    };
    if unit.ends_with(".timer") {
        (format!("Runs at set times  ·  {unit}"), (icon::CLOCK, AMBER))
    } else {
        (format!("Runs all the time  ·  {unit}"), (icon::SETTINGS, BLUE))
    }
}
