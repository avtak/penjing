//! Memory: what uses it now.

use crate::cui::{Align, B, FILL, L, T, Ui, color, icon, px};
use crate::pages::blocks::{
    card_title, glass, panel, refresh, row_text, size_text, skeletons, title_block, usage_bar_head,
};
use crate::util::{clip_words, human, safe_arg};
use crate::{Act, Confirm, Data, ReadKind, View, ask, memory_from_plugin};

pub fn memory(ui: &Ui, d: &Data, v: &mut View) {
    let edge = v.edge;
    let res = d.care.data.as_ref().and_then(|c| c.result("memory"));
    ui.row(L::new().w(FILL).gap(10.0).align(Align::Center), |ui| {
        title_block(ui, "Memory", "What your apps hold in memory right now. Stopping one frees it at once.");
        if refresh(ui, "Look again", d.care.busy(), false) {
            v.read(ReadKind::Care);
        }
    });
    let (used, total) = match memory_from_plugin(d) {
        Some((u, t, unit)) => {
            let m = match unit.as_str() {
                "GB" => 1073741824.0,
                "MB" => 1048576.0,
                "KB" => 1024.0,
                _ => 1.0,
            };
            (u * m, t * m)
        }
        None => (d.mem_used, d.mem_total),
    };
    glass(ui, edge, L::new().w(FILL).pad(20.0).gap(14.0), |ui| {
        use crate::rows::{BLUE, TEAL, VIOLET, legend, split_bar};
        let apps: f64 = res.map_or(0.0, |r| r.items.iter().map(|i| i.bytes).sum::<f64>()).min(used);
        let free = crate::cui::alpha_of(ui.token_color(crate::cui::Token::TextMuted), 0.45);
        usage_bar_head(ui, "In use", used, total);
        let full = total > 0.0 && used / total > 0.9;
        let parts = [
            ("Your apps", apps, if full { crate::rows::ROSE } else { TEAL }),
            ("The system and small apps", used - apps, if full { VIOLET } else { BLUE }),
        ];
        split_bar(ui, "memory", &parts.map(|(_, b, c)| (b, c)), total, 12.0);
        legend(ui, &[parts[0], parts[1], ("Free", (total - used).max(0.0), free)]);
    });
    if d.care.data.is_none() {
        skeletons(ui, edge, 4, |_| 80.0);
        return;
    }
    let Some(res) = res else {
        glass(ui, edge, L::new().w(FILL).pad(32.0), |ui| {
            ui.empty_state("Not available here", icon::ACTIVITY, "The memory plugin did not answer.", None);
        });
        return;
    };
    let max = res.items.iter().map(|i| i.bytes).fold(1.0, f64::max);
    panel(ui, edge, |ui| {
        ui.column(L::new().w(FILL).pad_x(20.0).pad_top(18.0).pad_bottom(8.0), |ui| {
            card_title(ui, "Your apps", "Biggest first, over 20 MB. Stop closes an app at once, without saving.");
        });
        if res.items.is_empty() {
            ui.column(L::new().pad(20.0), |ui| {
                ui.text("No app uses more than 20 MB.", T::new().color(color::TEXT_SECONDARY));
            });
        }
        for (k, it) in res.items.iter().enumerate() {
            let name = if it.name.is_empty() { &it.id } else { &it.name };
            let sign = match it.id.split(':').next() {
                Some("tab") => (icon::SQUARE_TERMINAL, crate::rows::SLATE),
                Some("svc") => (icon::SETTINGS, crate::rows::BLUE),
                _ => (icon::PACKAGE, crate::rows::SLATE),
            };
            ui.id_scope(k, |ui| {
                ui.row(L::new().w(FILL).pad_x(20.0).pad_y(10.0).gap(14.0).align(Align::Center), |ui| {
                    crate::rows::icon_or_tile(ui, &mut v.apps, it.icon.as_deref(), sign, 38.0);
                    row_text(ui, &clip_words(name, 36), Some(&it.detail));
                    ui.column(L::new().w(px(120.0)).gap(6.0).align(Align::End), |ui| {
                        size_text(ui, &human(it.bytes));
                        crate::rows::split_bar(ui, "meter", &[(it.bytes, crate::rows::TEAL)], max, 5.0);
                    });
                    if it.stop {
                        let busy = d.act_running(Act::Stop, Some(&it.id));
                        if ui.button("Stop", B::new().sm().loading(busy)) && !busy && safe_arg(&it.id) {
                            v.ask(Confirm::Stop { id: it.id.clone(), name: name.clone() }, ask::stop(name));
                        }
                    }
                });
            });
        }
        ui.gap(8.0);
    });
}
