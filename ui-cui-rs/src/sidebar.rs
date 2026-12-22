//! The sidebar and the keys that walk through it.

use crate::cui::{Align, B, FILL, Font, Key, L, MOD_ALT, MOD_PRIMARY, T, Ui, Variant, color, icon, px};
use crate::state::{Data, Page, View};
use crate::status::status_line;
use crate::{cui, pages, util};

/// Below this window height the sidebar drops each section's second line, so Backup and the Log button
/// (or the running job's card) still fit (KDE VM, 18.11.2026: at 760x520 they were cut off).
const COMPACT_BELOW: f32 = 700.0;

/// The lowest window the sections fit in one below the other, and the smallest the user can make. Only a small screen
/// at a high scale opens a lower one (1366 x 768 at 125% with the largest text): the sections scroll there.
pub(crate) const MIN_HEIGHT: i32 = 560;

/// Below this window width the sidebar shows only the sections' icons (their names are tooltips), so the window
/// still works as half of a 1366 px screen (683 px).
pub(crate) const NARROW_BELOW: f32 = 800.0;

/// The smallest window: a half of a 1366 px screen fits with room to spare.
pub(crate) const MIN_WIDTH: i32 = 640;

/// The sections in the sidebar's order: Battery only on a laptop with a battery.
fn shown_pages(d: &Data) -> Vec<Page> {
    Page::ALL.into_iter().filter(|p| *p != Page::Battery || d.has_battery).collect()
}

/// The shortcut that opens a section: Ctrl+1 for the first, Ctrl+0 for the tenth.
fn page_shortcut(n: usize) -> Option<String> {
    (n < 10).then(|| format!("Ctrl {}", (n + 1) % 10))
}

/// The section `step` places away from `now` in `pages`, going round at either end.
fn page_step(pages: &[Page], now: Page, step: isize) -> Page {
    let n = pages.len() as isize;
    match pages.iter().position(|p| *p == now) {
        Some(k) if n > 0 => pages[(k as isize + step).rem_euclid(n) as usize],
        _ => pages.first().copied().unwrap_or(now),
    }
}

/// The keys that move between sections: Ctrl+1..9 and Ctrl+0 by place, Alt+Up and Alt+Down to the one before
/// and after.
pub(crate) fn page_keys(ui: &Ui, d: &Data, v: &mut View) {
    let pages = shown_pages(d);
    for (n, key) in Key::DIGITS.into_iter().enumerate() {
        if ui.shortcut(MOD_PRIMARY, key)
            && let Some(p) = pages.get(n)
        {
            v.page = *p;
        }
    }
    if ui.shortcut(MOD_ALT, Key::Up) {
        v.page = page_step(&pages, v.page, -1);
    }
    if ui.shortcut(MOD_ALT, Key::Down) {
        v.page = page_step(&pages, v.page, 1);
    }
}

fn nav_row(ui: &Ui, d: &Data, v: &mut View, p: Page, compact: bool, narrow: bool) {
    let sub = status_line(d, v, p);
    let place = shown_pages(d).iter().position(|q| *q == p).and_then(page_shortcut);
    ui.id_scope(p as usize, |ui| {
        // Narrow: the icon alone, its name and state in the tooltip.
        let title = if narrow { "" } else { p.title() };
        if ui.list_item(
            title,
            Some(p.icon()),
            if compact || narrow || sub.is_empty() { None } else { Some(&sub) },
            v.page == p,
        ) {
            v.page = p;
        }
        if narrow {
            let mut tip = String::from(p.title());
            if !sub.is_empty() {
                tip = format!("{tip}: {sub}");
            }
            if let Some(k) = &place {
                tip = format!("{tip}  ({k})");
            }
            ui.tooltip(&tip);
        }
    });
}

/// The sections in `f`, in a scroll area of their own where the window is too low for them all.
fn sections(ui: &Ui, f: impl FnOnce(&Ui)) {
    if ui.viewport().1 < MIN_HEIGHT as f32 {
        ui.scroll("sections", FILL, 2.0, f);
    } else {
        f(ui);
        ui.spacer();
    }
}

/// The sidebar with only icons, for a narrow window.
fn sidebar_narrow(ui: &Ui, d: &Data, v: &mut View) {
    let edge = v.edge;
    let compact = ui.viewport().1 < COMPACT_BELOW;
    let l = L::new()
        .w(px(60.0))
        .h(FILL)
        .bg(color::SURFACE_MUTED)
        .border(1.0)
        .border_color(edge)
        .radius(pages::CARD_RADIUS)
        .elevation(cui::Elevation::Raised);
    ui.column(l.pad_x(6.0).pad_top(14.0).pad_bottom(10.0).gap(2.0).align(Align::Center), |ui| {
        ui.column(L::new().pad_bottom(if compact { 8.0 } else { 14.0 }), |ui| {
            if let Some(b) = v.bonsai {
                ui.image(b, px(30.0), px(30.0));
            }
        });
        sections(ui, |ui| {
            for (k, p) in shown_pages(d).iter().enumerate() {
                if k > 0 && matches!(p, Page::Cleanup | Page::Health) {
                    ui.column(L::new().w(FILL).pad_y(if compact { 3.0 } else { 6.0 }).pad_x(6.0), cui::Ui::separator);
                }
                nav_row(ui, d, v, *p, compact, true);
            }
        });
        let tip = match d.job_label() {
            Some(label) => format!("{label} is running. Show the log"),
            None if v.log_open => "Hide the log".into(),
            None => "Show the log".into(),
        };
        let busy = d.job_label().is_some();
        if ui.icon_button(
            icon::SQUARE_TERMINAL,
            B::new().variant(Variant::Ghost).tooltip(&tip).shortcut("Ctrl L").loading(busy),
        ) {
            v.log_open = !v.log_open;
        }
        if ui.icon_button(icon::SETTINGS, B::new().variant(Variant::Ghost).tooltip("Preferences").shortcut("Ctrl ,")) {
            v.prefs_open = true;
        }
    });
}

pub(crate) fn sidebar(ui: &Ui, d: &Data, v: &mut View) {
    if ui.viewport().0 < NARROW_BELOW {
        return sidebar_narrow(ui, d, v);
    }
    let edge = v.edge;
    let compact = ui.viewport().1 < COMPACT_BELOW;
    let l = L::new()
        .w(px(256.0))
        .h(FILL)
        .bg(color::SURFACE_MUTED)
        .border(1.0)
        .border_color(edge)
        .radius(pages::CARD_RADIUS)
        .elevation(cui::Elevation::Raised);
    ui.column(l.pad_x(12.0).pad_top(16.0).pad_bottom(12.0).gap(2.0), |ui| {
        ui.row(L::new().w(FILL).gap(10.0).pad_left(6.0).pad_bottom(18.0).align(Align::Center), |ui| {
            if let Some(b) = v.bonsai {
                ui.image(b, px(34.0), px(34.0));
            }
            ui.column(L::new().w(FILL), |ui| {
                ui.text("Penjing", T::new().font(Font::DISPLAY).size(18.0));
                ui.text("Looks after this laptop", T::new().size(12.0).color(color::TEXT_SECONDARY).nowrap(true));
            });
            if ui.icon_button(icon::SETTINGS, B::new().tooltip("Preferences").shortcut("Ctrl ,")) {
                v.prefs_open = true;
            }
        });
        sections(ui, |ui| {
            nav_row(ui, d, v, Page::Updates, compact, false);
            nav_row(ui, d, v, Page::Apps, compact, false);
            separator_pad(ui);
            for p in [Page::Cleanup, Page::Storage, Page::Projects, Page::Memory, Page::Startup] {
                nav_row(ui, d, v, p, compact, false);
            }
            if d.has_battery {
                nav_row(ui, d, v, Page::Battery, compact, false);
            }
            separator_pad(ui);
            nav_row(ui, d, v, Page::Health, compact, false);
            nav_row(ui, d, v, Page::Backup, compact, false);
        });
        if let Some(label) = d.job_label() {
            // One row, as tall as the Log button it stands in for, so the sidebar never grows past the window.
            ui.row(L::new().w(FILL).h(px(32.0)).pad_left(12.0).pad_right(4.0).gap(8.0).align(Align::Center), |ui| {
                ui.spinner(14.0, cui::SpinnerStyle::Comet, Some(color::ACCENT));
                ui.column(L::new().w(FILL), |ui| {
                    ui.text(&util::clip_middle(label, 20), T::new().size(13.0).font(Font::MEDIUM).nowrap(true));
                });
                if ui.button(if v.log_open { "Hide log" } else { "Log" }, B::new().variant(Variant::Link).sm()) {
                    v.log_open = !v.log_open;
                }
            });
        } else {
            ui.row(L::new().w(FILL).pad_left(4.0), |ui| {
                let label = if v.log_open { "Hide the log" } else { "Log" };
                if ui
                    .button(label, B::new().icon(icon::SQUARE_TERMINAL).variant(Variant::Ghost).sm().shortcut("Ctrl L"))
                {
                    v.log_open = !v.log_open;
                }
            });
        }
    });
}

fn separator_pad(ui: &Ui) {
    ui.column(L::new().w(FILL).pad_y(8.0).pad_x(10.0), cui::Ui::separator);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn section_keys_follow_the_sidebar() {
        let all: Vec<Page> = Page::ALL.into();
        let no_battery: Vec<Page> = Page::ALL.into_iter().filter(|p| *p != Page::Battery).collect();
        assert_eq!(page_step(&all, Page::Updates, 1), Page::Apps);
        assert_eq!(page_step(&all, Page::Updates, -1), Page::Backup);
        assert_eq!(page_step(&all, Page::Backup, 1), Page::Updates);
        assert_eq!(page_step(&no_battery, Page::Startup, 1), Page::Health);
        // A section that is not shown (Battery, once the battery is gone) goes to the first.
        assert_eq!(page_step(&no_battery, Page::Battery, 1), Page::Updates);
        assert_eq!(page_shortcut(0).as_deref(), Some("Ctrl 1"));
        assert_eq!(page_shortcut(8).as_deref(), Some("Ctrl 9"));
        assert_eq!(page_shortcut(9).as_deref(), Some("Ctrl 0"));
        assert_eq!(page_shortcut(10), None);
        assert_eq!(Key::DIGITS.len(), 10);
    }
}
