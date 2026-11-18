//! The welcome: three short steps, shown the first time the window opens (and from Preferences > About), and the
//! link to the guide. Plain words: what Penjing does and promises, the choices worth making at the start, and what
//! to know before changing a system. It has to fit the smallest window (760x560) without scrolling.

use crate::cui::{Align, B, Dir, FILL, Font, L, T, Ui, Variant, color, icon, px};
use crate::{Cmd, Data, ReadKind, View, look, style_row, pages, reminder_switch};

/// The guide, opened in the browser (the same way More info opens a link).
pub const GUIDE_URL: &str = "https://github.com/avtak/penjing/blob/main/docs/GUIDE.md";

/// The sentence the last step is built around.
pub const NO_WARRANTY: &str = "Penjing changes your system. It shows you each change first. It comes with no warranty: see the licence (GPL-3.0).";

/// What Penjing promises, one line each.
pub const PROMISES: [&str; 4] = [
    "It shows you what it will do first.",
    "It never removes your work. Files go to the Trash.",
    "It uses root only through the system's password dialog.",
    "Every change is written to History, in Preferences.",
];

pub const STEPS: usize = 3;

pub fn open_guide(v: &mut View) {
    v.q.push(Cmd::MoreInfo { appstream: None, homepage: Some(GUIDE_URL.into()) });
}

/// Opens the welcome at its first step (and looks at the root helper, for the second).
pub fn open(v: &mut View, step: usize) {
    v.welcome_open = true;
    v.welcome_step = step.min(STEPS - 1);
    v.read(ReadKind::Helper);
}

fn heading(ui: &Ui, s: &str) {
    ui.text(s, T::new().font(Font::MEDIUM).size(15.0));
}

fn step_welcome(ui: &Ui) {
    ui.column(L::new().w(FILL).gap(10.0), |ui| {
        ui.text("Penjing updates this laptop from every source and looks after it: your apps, cleanup, storage, memory, startup, battery, health and backup.", T::new().size(14.0).color(color::TEXT_SECONDARY));
        ui.gap(2.0);
        heading(ui, "What Penjing promises");
        for p in PROMISES {
            ui.row(L::new().w(FILL).gap(10.0).align(Align::Start), |ui| {
                ui.column(L::new().pad_top(2.0), |ui| ui.icon(icon::CIRCLE_CHECK, 15.0, color::ACCENT));
                ui.column(L::new().w(FILL), |ui| ui.text(p, T::new().size(14.0)));
            });
        }
    });
}

fn step_choices(ui: &Ui, d: &Data, v: &mut View) {
    ui.column(L::new().w(FILL).gap(10.0), |ui| {
        style_row(ui, v);
        ui.separator();
        reminder_switch(ui, d, v);
        ui.separator();
        ui.row(L::new().w(FILL).gap(12.0).align(Align::Center), |ui| {
            pages::row_text(ui, "Root helper (optional)", Some("It adds the battery limit, root cleanups, vendor repositories and Arch upgrades."));
            match d.helper.data.as_ref() {
                Some(h) if h.installed && h.current => ui.badge("Installed", None, crate::cui::ControlSize::Sm, crate::cui::Tone::Neutral),
                Some(h) if h.installed => ui.badge("Older one installed", None, crate::cui::ControlSize::Sm, crate::cui::Tone::Neutral),
                Some(_) => ui.badge("Not installed", None, crate::cui::ControlSize::Sm, crate::cui::Tone::Neutral),
                None => ui.text(if d.helper.busy() { "Looking ..." } else { "" }, T::new().size(12.5).color(color::TEXT_MUTED)),
            }
        });
        if let Some(h) = d.helper.data.as_ref().filter(|h| !h.current) {
            let lead = if h.installed {
                "Update it once in a terminal. Penjing never runs this itself, and it asks before it installs:"
            } else {
                "To add it, run this once in a terminal. Penjing never runs it itself, and it asks before it installs:"
            };
            ui.text(lead, T::new().size(12.5).color(color::TEXT_SECONDARY));
            pages::command_line(ui, "copy-helper", &h.command);
        }
    });
}

fn step_before(ui: &Ui, v: &mut View) {
    ui.column(L::new().w(FILL).gap(12.0), |ui| {
        ui.row(L::new().w(FILL).gap(10.0).align(Align::Start), |ui| {
            ui.column(L::new().pad_top(2.0), |ui| ui.icon(icon::TRIANGLE_ALERT, 16.0, color::WARNING));
            ui.column(L::new().w(FILL), |ui| ui.text(NO_WARRANTY, T::new().font(Font::MEDIUM).size(14.0)));
        });
        ui.gap(2.0);
        heading(ui, "Where to find help");
        ui.row(L::new().w(FILL).gap(10.0).align(Align::Start), |ui| {
            ui.column(L::new().pad_top(2.0), |ui| ui.icon(icon::CIRCLE_HELP, 15.0, color::ACCENT));
            ui.column(L::new().w(FILL).gap(6.0), |ui| {
                ui.text("The guide goes through every section and says what each button does and what asks for a password.", T::new().size(14.0));
                if ui.button("How to use Penjing", B::new().sm().variant(Variant::Link)) {
                    open_guide(v);
                }
            });
        });
        ui.row(L::new().w(FILL).gap(10.0).align(Align::Start), |ui| {
            ui.column(L::new().pad_top(2.0), |ui| ui.icon(icon::CLOCK, 15.0, color::ACCENT));
            ui.column(L::new().w(FILL), |ui| ui.text("Preferences > History lists every change Penjing made, and how it ended. Preferences > About shows this welcome again.", T::new().size(14.0)));
        });
    });
}

/// Three small dots, the current one filled.
fn dots(ui: &Ui, step: usize) {
    ui.row(L::new().w(FILL).gap(8.0).justify(crate::cui::Justify::Center).pad_top(6.0), |ui| {
        for k in 0..STEPS {
            let c = if k == step { color::ACCENT } else { color::TEXT_MUTED };
            ui.boxed(Dir::Stack, L::new().w(px(8.0)).h(px(8.0)).radius(4.0).bg(c), |_| {});
        }
    });
}

pub fn dialog(ui: &Ui, d: &Data, v: &mut View) {
    let was_open = v.welcome_open;
    let mut open = v.welcome_open;
    let (mut back, mut next, mut done) = (false, false, false);
    let step = v.welcome_step.min(STEPS - 1);
    let title = ["Welcome to Penjing", "Your choices", "Before you start"][step];
    ui.dialog(title, &mut open, None, 560.0, |ui| {
        // The same height on every step, so the dialog does not jump when Next is pressed.
        ui.column(L::new().w(FILL).h(px(316.0)), |ui| match step {
            0 => step_welcome(ui),
            1 => step_choices(ui, d, v),
            _ => step_before(ui, v),
        });
        dots(ui, step);
        ui.dialog_footer(|ui| {
            if step > 0 && ui.button("Back", B::new()) {
                back = true;
            }
            if step + 1 < STEPS {
                if ui.button("Next", B::new().variant(Variant::Primary)) && was_open {
                    next = true;
                }
            } else if ui.button("Start", B::new().variant(Variant::Primary)) && was_open {
                done = true;
            }
        });
    });
    if back {
        v.welcome_step = step - 1;
    }
    if next {
        v.welcome_step = step + 1;
    }
    v.welcome_open = open && !done;
    // Closed by Start, Esc or the corner x: it was seen, and it is not shown again by itself.
    if was_open
        && !v.welcome_open
        && v.welcome_remember
        && let Err(e) = look::set_welcomed()
    {
        v.toast(format!("Could not keep that the welcome was shown: {e}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_are_plain() {
        // Plain English, short sentences, no em-dash; the sentence the licence promise rests on stays whole.
        for s in PROMISES.iter().chain([&NO_WARRANTY]) {
            assert!(!s.contains('\u{2014}'), "{s}");
        }
        assert!(NO_WARRANTY.contains("no warranty") && NO_WARRANTY.contains("GPL-3.0"));
        assert_eq!(PROMISES.len(), 4);
        assert!(GUIDE_URL.ends_with("docs/GUIDE.md"));
    }
}
