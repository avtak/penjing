//! The building blocks every section is drawn with: cards, titles, small print, rows.

use crate::cui::{Align, B, Color, Elevation, FILL, Font, L, T, Ui, color, icon, pct};
use crate::util::human;

/// The corner of every card, the sidebar and the log.
pub const CARD_RADIUS: f32 = 18.0;

/// A glass surface without padding, for lists whose rows carry their own (a CUI card treats pad 0 as 24).
pub fn panel<R>(ui: &Ui, edge: Color, f: impl FnOnce(&Ui) -> R) -> R {
    let l = L::new()
        .w(FILL)
        .bg(color::SURFACE)
        .border(1.0)
        .border_color(edge)
        .radius(CARD_RADIUS)
        .elevation(Elevation::Raised);
    ui.column(l, f)
}

/// A glass surface with padding, in place of a CUI card (which rests on a plain hairline).
pub fn glass<R>(ui: &Ui, edge: Color, l: L, f: impl FnOnce(&Ui) -> R) -> R {
    ui.column(l.bg(color::SURFACE).border(1.0).border_color(edge).radius(CARD_RADIUS).elevation(Elevation::Raised), f)
}

pub fn secondary(ui: &Ui, s: &str) {
    ui.text(s, T::new().size(12.5).color(color::TEXT_SECONDARY));
}

/// A panel inside a dialog: a smaller corner than the dialog's own, so the two curves do not fight.
pub fn inset<R>(ui: &Ui, edge: Color, l: L, f: impl FnOnce(&Ui) -> R) -> R {
    ui.column(l.bg(color::SURFACE_MUTED).border(1.0).border_color(edge).radius(12.0), f)
}

pub fn muted(ui: &Ui, s: &str, size: f32) {
    ui.text(s, T::new().size(size).color(color::TEXT_MUTED));
}

pub fn title_block(ui: &Ui, title: &str, sub: &str) {
    ui.column(L::new().w(FILL).gap(6.0), |ui| {
        ui.text(title, T::new().font(Font::DISPLAY).size(28.0));
        if !sub.is_empty() {
            ui.text(sub, T::new().size(14.0).color(color::TEXT_SECONDARY));
        }
    });
}

pub fn card_title(ui: &Ui, title: &str, desc: &str) {
    ui.column(L::new().w(FILL).gap(4.0), |ui| {
        ui.text(title, T::new().font(Font::MEDIUM).size(15.0));
        if !desc.is_empty() {
            secondary(ui, desc);
        }
    });
}

/// A list row: a title and a quieter line under it. The caller adds what goes at the end.
pub fn row_text(ui: &Ui, title: &str, sub: Option<&str>) {
    ui.column(L::new().w(FILL).gap(3.0), |ui| {
        ui.text(title, T::new().font(Font::MEDIUM).nowrap(true));
        if let Some(s) = sub.filter(|s| !s.is_empty()) {
            secondary(ui, s);
        }
    });
}

/// "In use   9.2 GB of 16.0 GB": the line over a bar.
pub(crate) fn usage_bar_head(ui: &Ui, label: &str, used: f64, total: f64) {
    ui.row(L::new().w(FILL).gap(8.0).align(Align::Center), |ui| {
        ui.text(label, T::new().font(Font::MEDIUM));
        ui.spacer();
        ui.text(
            &format!("{} of {}", human(used), human(total)),
            T::new().size(12.5).color(color::TEXT_SECONDARY).tabular(true),
        );
    });
}

pub fn size_text(ui: &Ui, s: &str) {
    ui.text(s, T::new().size(13.0).color(color::TEXT_SECONDARY).tabular(true).nowrap(true));
}

pub fn row_sep(ui: &Ui) {
    ui.column(L::new().w(FILL).pad_x(20.0), Ui::separator);
}

pub(crate) fn refresh(ui: &Ui, tip: &str, loading: bool, disabled: bool) -> bool {
    ui.icon_button(icon::REFRESH_CW, B::new().tooltip(tip).loading(loading).disabled(disabled))
}

pub(crate) fn skeletons(ui: &Ui, edge: Color, n: usize, w: impl Fn(usize) -> f32) {
    glass(ui, edge, L::new().w(FILL).pad(24.0).gap(14.0), |ui| {
        for k in 0..n {
            ui.skeleton(pct(w(k)), 14.0);
        }
    });
}

/// A title and a quieter text under it that wraps (a detail of a few sentences).
pub(crate) fn row_text_wrapped(ui: &Ui, title: &str, detail: &str) {
    ui.column(L::new().w(FILL).gap(3.0), |ui| {
        ui.text(title, T::new().font(Font::MEDIUM));
        if !detail.is_empty() {
            secondary(ui, detail);
        }
    });
}

pub fn command_line(ui: &Ui, id: &str, cmd: &str) {
    let l = L::new()
        .w(FILL)
        .gap(8.0)
        .pad_left(14.0)
        .pad_right(6.0)
        .pad_y(6.0)
        .radius(10.0)
        .bg(color::SURFACE_MUTED)
        .align(Align::Center);
    ui.row(l, |ui| {
        ui.text("$", T::new().font(Font::MONO).size(12.5).color(color::TEXT_MUTED));
        ui.text(cmd, T::new().font(Font::MONO).size(12.5).width(FILL));
        ui.copy_button(id, cmd);
    });
}
