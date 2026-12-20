//! Backup: the setup snapshot, and what exists only on this laptop.

use crate::cui::{Align, B, Dir, FILL, Font, Justify, L, T, Ui, Variant, color, icon, px};
use crate::pages::blocks::{card_title, command_line, glass, muted, refresh, secondary, title_block};
use crate::pages::checks::checks_card;
use crate::util::{date, home_dir, tilde};
use crate::{Act, Data, ReadKind, View, argv};

pub fn backup(ui: &Ui, d: &Data, v: &mut View) {
    let edge = v.edge;
    let busy = d.act_running(Act::Save, None);
    ui.row(L::new().w(FILL).gap(10.0).align(Align::Center), |ui| {
        title_block(ui, "Backup", "Record what is installed in one file, to set up a new laptop the same way.");
    });
    let shown = tilde(&d.backup_path, &home_dir());
    glass(ui, edge, L::new().w(FILL).pad(20.0).gap(18.0), |ui| {
        ui.row(L::new().w(FILL).gap(16.0).align(Align::Center), |ui| {
            let l = L::new().w(px(44.0)).h(px(44.0)).radius(12.0).bg(color::ACCENT_SUBTLE).align(Align::Center).justify(Justify::Center);
            ui.boxed(Dir::Stack, l, |ui| ui.icon(icon::ARCHIVE, 20.0, color::ACCENT));
            ui.column(L::new().w(FILL).gap(3.0), |ui| {
                ui.text("Setup snapshot", T::new().font(Font::MEDIUM).size(15.0));
                secondary(ui, "System packages, Flatpaks, Snaps, developer tools, every app Penjing updates, GNOME extensions and extra repositories (their addresses only). Not your files, logins or settings.");
            });
            if ui.button(if busy { "Saving" } else { "Save snapshot" }, B::new().variant(Variant::Primary).icon(icon::SAVE).loading(busy)) && !busy {
                v.act(Act::Save, "", "", argv(&["setup", "save"]));
            }
        });
        ui.separator();
        ui.row(L::new().w(FILL).gap(24.0), |ui| {
            ui.column(L::new().gap(3.0), |ui| {
                muted(ui, "Last saved", 12.0);
                let when = d.backup_time.map_or_else(
                    || "Never".to_string(),
                    |t| format!("{} at {}", date(t as f64), crate::util::clock(t as f64)),
                );
                ui.text(&when, T::new().font(Font::MEDIUM));
            });
            ui.column(L::new().w(FILL).gap(3.0), |ui| {
                muted(ui, "Where", 12.0);
                ui.text(&shown, T::new().font(Font::MONO).size(12.5));
            });
        });
        if !d.backup_msg.is_empty() {
            ui.text(&d.backup_msg, T::new().size(12.0).color(color::TEXT_SECONDARY));
        }
    });
    let res = d.checks.data.as_ref().and_then(|c| c.result("backup-check"));
    ui.row(L::new().w(FILL).gap(10.0).pad_top(6.0).align(Align::Center), |ui| {
        card_title(
            ui,
            res.and_then(|r| r.group.as_deref()).unwrap_or("What else is backed up"),
            res.and_then(|r| r.description.as_deref())
                .unwrap_or("Backup tools, and what in your home folder exists nowhere else."),
        );
        if refresh(ui, "Look again", d.checks.busy(), false) {
            v.read(ReadKind::Checks);
        }
    });
    checks_card(ui, d, edge, "backup-check", false);
    glass(ui, edge, L::new().w(FILL).pad(20.0).gap(12.0), |ui| {
        card_title(
            ui,
            "Restore on a new laptop",
            "Restoring stays on the command line. Look at what it would do first, then run it without --dry-run.",
        );
        ui.gap(2.0);
        let quoted = shell_quote(&shown);
        command_line(ui, "copy-dry", &format!("penjing setup restore {quoted} --dry-run"));
        command_line(ui, "copy-real", &format!("penjing setup restore {quoted}"));
        muted(
            ui,
            "A snapshot can name any package and app: restore your own snapshots, not one from someone else.",
            12.0,
        );
    });
}

/// A path for a command line to copy: as it is when it is plain, otherwise in single quotes, so that pasting it
/// runs exactly the command shown (`~/` stays outside the quotes, so the shell still expands it).
pub fn shell_quote(p: &str) -> String {
    let plain = |s: &str| s.chars().all(|c| c.is_ascii_alphanumeric() || "/._-+,:@%".contains(c));
    let (head, rest) = if let Some(r) = p.strip_prefix("~/") { ("~/", r) } else { ("", p) };
    if plain(rest) && !rest.starts_with('-') {
        return p.to_string();
    }
    format!("{head}'{}'", rest.replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    use super::shell_quote;

    #[test]
    fn quoting() {
        assert_eq!(shell_quote("~/.config/penjing/setup.toml"), "~/.config/penjing/setup.toml");
        assert_eq!(shell_quote("~/my files/setup.toml"), "~/'my files/setup.toml'");
        assert_eq!(shell_quote("/tmp/a'b;rm x"), "'/tmp/a'\\''b;rm x'");
        assert_eq!(shell_quote("/x/$(id)"), "'/x/$(id)'");
    }
}
