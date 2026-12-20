//! Battery: the power mode and the charge limit.

use crate::cui::{Align, B, FILL, Font, Icon, L, T, Tone, Ui, Variant, color, icon};
use crate::pages::blocks::{card_title, glass, skeletons, title_block};
use crate::status::power_label;
use crate::util::safe_arg;
use crate::{Act, Confirm, Data, View, ask};

pub fn battery(ui: &Ui, d: &Data, v: &mut View) {
    let edge = v.edge;
    let care = d.care.data.as_ref();
    let prof = care.and_then(|c| c.setting("power", "profile"));
    let lim = care.and_then(|c| c.setting("battery", "charge-limit"));
    ui.row(L::new().w(FILL).gap(10.0).align(Align::Center), |ui| {
        title_block(ui, "Battery", "How this laptop uses power, and where charging stops.");
    });
    if care.is_none() {
        skeletons(ui, edge, 3, |_| 70.0);
        return;
    }
    if let Some(p) = prof
        && !p.options.is_empty()
    {
        glass(ui, edge, L::new().w(FILL).pad(20.0).gap(16.0), |ui| {
            card_title(ui, "Power mode", &p.note);
            let names: Vec<&str> = p.options.iter().map(|o| power_label(o)).collect();
            let icons: Vec<Icon> = p
                .options
                .iter()
                .map(|o| match o.as_str() {
                    "power-saver" => icon::BATTERY,
                    "performance" => icon::ZAP,
                    _ => icon::ACTIVITY,
                })
                .collect();
            let id = if p.id.is_empty() { "profile" } else { p.id.as_str() };
            let busy = d.act_running(Act::Set, Some(id));
            let before = v.power_idx;
            if ui.segmented("power", &names, Some(&icons), &mut v.power_idx, true) {
                match p.options.get(v.power_idx) {
                    // While a change is on its way, the control stays where it was: it shows what is being set.
                    _ if busy => v.power_idx = before,
                    Some(val) if safe_arg(id) && safe_arg(val) => v.set_value(id, val),
                    _ => v.power_idx = before,
                }
            }
        });
    }
    if let Some(l) = lim {
        let (min, max, step) =
            (l.min.unwrap_or(0.0) as f32, l.max.unwrap_or(100.0) as f32, l.step.unwrap_or(1.0) as f32);
        let busy = d.act_running(Act::Set, Some("charge-limit"));
        let warnings = care.and_then(|c| c.result("battery")).map_or(&[][..], |r| r.warnings.as_slice());
        glass(ui, edge, L::new().w(FILL).pad(20.0).gap(16.0), |ui| {
            ui.row(L::new().w(FILL).gap(16.0).align(Align::Start), |ui| {
                card_title(ui, "Charge limit", &l.note);
                let shown = if l.locked.is_empty() { v.charge } else { l.value_num().unwrap_or(0.0) as f32 };
                ui.text(
                    &format!("{:.0}{}", shown, l.unit),
                    T::new().font(Font::DISPLAY).size(34.0).tabular(true).color(color::ACCENT),
                );
            });
            // Two tools that both set the limit take turns: whichever wrote last wins. Say so, never fight them.
            for (i, w) in warnings.iter().enumerate() {
                ui.id_scope(i, |ui| ui.alert(&w.title, &w.detail, Tone::Warning));
            }
            // The system's own setting is on: it sets the limit, so Penjing shows it and offers no slider.
            if !l.locked.is_empty() {
                ui.alert("Set by your system", &l.locked, Tone::Info);
                return;
            }
            ui.row(L::new().w(FILL).gap(16.0).align(Align::Center), |ui| {
                ui.column(L::new().w(FILL), |ui| {
                    ui.slider("Stop charging at", &mut v.charge, min, max, step, "%.0f%%");
                });
                let same = (v.charge - v.charge_now).abs() < 0.5;
                let label = if busy { "Waiting for the password" } else { "Apply" };
                if ui.button(label, B::new().variant(Variant::Primary).sm().disabled(!busy && same).loading(busy))
                    && !busy
                {
                    let value = format!("{:.0}", v.charge);
                    v.ask(Confirm::ChargeLimit { value: value.clone() }, ask::charge_limit(&value, &l.unit, max));
                }
            });
        });
    }
    if prof.is_none() && lim.is_none() {
        glass(ui, edge, L::new().w(FILL).pad(32.0), |ui| {
            let note = care
                .and_then(|c| c.result("battery"))
                .and_then(|r| r.note.as_deref())
                .unwrap_or("This laptop offers no power mode or charge limit.");
            ui.empty_state("Nothing to set here", icon::BATTERY, note, None);
        });
    }
}
