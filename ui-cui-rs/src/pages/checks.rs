//! Health, and the rows of checks that Backup shows too.

use crate::cui::{Align, Color, FILL, L, Tone, Ui, color, icon};
use crate::model::CheckRow;
use crate::pages::blocks::{muted, panel, refresh, row_sep, row_text_wrapped, skeletons, title_block};
use crate::util::clip_words;
use crate::{Data, ReadKind, View};

/// One check: its mark, name and what was found. `green`: whether "ok" may be drawn as a green tick (Health); the
/// backup check draws it plainly, as "nothing found where it looked" is not "safe".
fn check_rows(ui: &Ui, edge: Color, rows: &[CheckRow], green: bool) {
    panel(ui, edge, |ui| {
        for (k, c) in rows.iter().enumerate() {
            ui.id_scope(k, |ui| {
                if k > 0 {
                    row_sep(ui);
                }
                ui.row(L::new().w(FILL).pad_x(20.0).pad_y(14.0).gap(12.0).align(Align::Start), |ui| {
                    let (i, col) = match c.level() {
                        "ok" if green => (icon::CIRCLE_CHECK, color::SUCCESS),
                        "ok" => (icon::CHECK, color::TEXT_MUTED),
                        "warn" => (icon::TRIANGLE_ALERT, color::WARNING),
                        "bad" => (icon::CIRCLE_ALERT, color::DANGER),
                        _ => (icon::CIRCLE_HELP, color::TEXT_MUTED),
                    };
                    ui.column(L::new().pad_top(2.0), |ui| ui.icon(i, 16.0, col));
                    row_text_wrapped(ui, if c.name.is_empty() { &c.id } else { &c.name }, &clip_words(&c.detail, 48));
                });
            });
        }
    });
}

/// A checks plugin's answer, its error, or skeletons while it runs.
pub(crate) fn checks_card(ui: &Ui, d: &Data, edge: Color, plugin: &str, green: bool) {
    let data = d.checks.data.as_ref();
    match (data.and_then(|c| c.result(plugin)), data.and_then(|c| c.plugin(plugin))) {
        (Some(r), _) if !r.checks.is_empty() => check_rows(ui, edge, &r.checks, green),
        (_, Some(p)) if p.error.is_some() => {
            ui.alert("Could not look", p.error.as_deref().unwrap_or(""), Tone::Danger);
        }
        _ if d.checks.busy() || data.is_none() && d.checks.err.is_empty() => {
            skeletons(ui, edge, 4, |k| if k % 2 == 1 { 55.0 } else { 80.0 });
        }
        _ if !d.checks.err.is_empty() => ui.alert("Could not look", &d.checks.err, Tone::Danger),
        _ => muted(ui, "This check is not installed or is switched off (Preferences > Sources).", 12.5),
    }
}

pub fn health(ui: &Ui, d: &Data, v: &mut View) {
    let edge = v.edge;
    let desc = d.checks.data.as_ref().and_then(|c| c.result("health")).and_then(|r| r.description.clone());
    ui.row(L::new().w(FILL).gap(10.0).align(Align::Center), |ui| {
        title_block(
            ui,
            "Health",
            desc.as_deref().unwrap_or("A few read-only checks. Nothing here changes the system."),
        );
        if refresh(ui, "Look again", d.checks.busy(), false) {
            v.read(ReadKind::Checks);
        }
    });
    checks_card(ui, d, edge, "health", true);
}
