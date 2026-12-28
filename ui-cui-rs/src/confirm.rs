//! The question before a change (its words are in ask.rs), and the log of what ran.

use crate::answers::OWN_JOB;
use crate::cui::{Align, B, Color, FILL, Font, Icon, L, T, Ui, Variant, color, icon};
use crate::state::{Act, Confirm, Data, View, argv};
use crate::{cui, pages, util};

/// One line of a confirmation: a mark, then the sentence.
fn ask_line(ui: &Ui, mark: Icon, tone: Color, text: &str) {
    ui.row(L::new().w(FILL).gap(10.0).align(Align::Start), |ui| {
        ui.column(L::new().pad_top(2.0), |ui| ui.icon(mark, 15.0, tone));
        ui.column(L::new().w(FILL), |ui| ui.text(text, T::new().size(14.0)));
    });
}

pub(crate) fn confirmation(ui: &Ui, v: &mut View) {
    let Some(q) = v.question.take() else { return };
    let mut open = v.confirm_open;
    let (mut go, mut close) = (false, false);
    let was_open = v.confirm_open;
    let w = &q.words;
    ui.dialog(&w.title, &mut open, None, 440.0, |ui| {
        ui.column(L::new().w(FILL).gap(10.0).pad_bottom(4.0), |ui| {
            ask_line(ui, icon::INFO, color::TEXT_SECONDARY, &w.happens);
            ask_line(ui, icon::LOCK, color::TEXT_SECONDARY, &w.asks);
            if w.final_ {
                ask_line(ui, icon::TRIANGLE_ALERT, if w.danger { color::DANGER } else { color::WARNING }, &w.undo);
            } else {
                ask_line(ui, icon::CIRCLE_CHECK, color::ACCENT, &w.undo);
            }
        });
        ui.dialog_footer(|ui| {
            if ui.button("Cancel", B::new()) {
                close = true;
            }
            // Only while it is really open: a click while it fades out does nothing.
            let b = B::new().variant(if w.danger { Variant::Danger } else { Variant::Primary });
            if ui.button(&w.action, b) && was_open {
                go = true;
                close = true;
            }
        });
    });
    v.confirm_open = open && !close;
    if go {
        match &q.what {
            Confirm::Stop { id, name } => v.act(Act::Stop, id, name, argv(&["stop", id, "-y"])),
            Confirm::Clear { id, app } => v.act(Act::Clear, id, app, argv(&["appdata", "clear", id, "-y"])),
            Confirm::TrashOld { group, until } => v.act(
                Act::Trash,
                &format!("old:{group}"),
                "",
                argv(&["trash", "--old", group, "--until", &format!("{until:.0}"), "-y"]),
            ),
            Confirm::Clean { ids } => {
                let mut args = argv(&["clean", "-y"]);
                args.extend(ids.iter().cloned());
                v.job("Cleanup", args, None);
            }
            Confirm::UpdateAll => v.job(crate::waits::ALL, argv(&["update", "-y", "--no-summary"]), None),
            Confirm::UpdateOne { plugin, id, name } => {
                v.job(name.clone(), argv(&["update", "-p", plugin, "-y", "--no-summary", id]), None);
            }
            Confirm::UpdateOwn => {
                v.job(OWN_JOB, argv(&["update", "-p", "system", "-y", "--no-summary", "penjing"]), None);
            }
            Confirm::AddRepo { id, name } => {
                v.add.open = false;
                let note = format!("{name}'s official repository is added. It now updates with System packages.");
                v.job_with_note(format!("Add {name}"), argv(&["repo", "add", id, "-y"]), note);
            }
            Confirm::Flathub { page, name } => {
                v.add.open = false;
                let note = format!("{name} is installed. It updates with Flatpak apps.");
                v.job_with_note(format!("Install {name}"), argv(&["add", page, "--write", "-y"]), note);
            }
            Confirm::SetupSource { id, name, note } => {
                v.job_with_note(format!("Set up {name}"), argv(&["setup-source", id, "-y"]), note.clone());
            }
            Confirm::SourceOff { id, name } => {
                let note = "The source is off. What came from it stays installed.".to_string();
                v.job_with_note(format!("Turn off {name}"), argv(&["repo", "off", id, "-y"]), note);
            }
            Confirm::ChargeLimit { value } => v.set_value("charge-limit", value),
            Confirm::GoBack { id, name, version } => {
                let note = format!("{name} is back on {version}.");
                v.job_with_note(format!("{name}, going back"), argv(&["go-back", id, "-y"]), note);
            }
            Confirm::Get { id, name } => {
                let note = format!("{name} is installed. It updates with the rest.");
                v.job_with_note(format!("Install {name}"), argv(&["get", id, "-y"]), note);
            }
            Confirm::GetPackage { name } => {
                let note = format!("{name} is installed. It updates with System packages.");
                v.job_with_note(format!("Install {name}"), argv(&["packages", "install", name, "-y"]), note);
            }
            Confirm::Suggested { id, name } => {
                v.job_with_note(
                    format!("Install {name}"),
                    argv(&["suggestions", "accept", id, "-y"]),
                    format!("{name} is added. Penjing keeps it up to date."),
                );
            }
        }
    }
    v.question = Some(q); // kept while the dialog fades out
}

pub(crate) fn log_panel(ui: &Ui, d: &Data, v: &mut View) {
    let edge = v.edge;
    let l = L::new()
        .w(FILL)
        .pad_x(18.0)
        .pad_top(10.0)
        .pad_bottom(12.0)
        .gap(8.0)
        .bg(color::SURFACE)
        .border(1.0)
        .border_color(edge)
        .radius(pages::CARD_RADIUS);
    ui.column(l.elevation(cui::Elevation::Raised), |ui| {
        ui.row(L::new().w(FILL).gap(8.0).align(Align::Center), |ui| {
            ui.icon(icon::SQUARE_TERMINAL, 14.0, color::TEXT_SECONDARY);
            ui.text("Log", T::new().font(Font::MEDIUM));
            let what = if d.eng.bin() == "penjing" {
                "What Penjing prints, live.".to_string()
            } else {
                format!("What {} prints, live.", util::base_name(d.eng.bin()))
            };
            ui.text(&what, T::new().size(12.0).color(color::TEXT_MUTED).nowrap(true));
            ui.spacer();
            if ui.icon_button(icon::X, B::new().tooltip("Hide the log").sm()) {
                v.log_open = false;
            }
        });
        ui.log_view("log", &mut v.log, 210.0);
    });
}
