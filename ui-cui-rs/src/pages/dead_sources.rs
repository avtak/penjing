//! Updates: a package source that is gone. Its server says "not found", so what came from it stays on its version for
//! good, and no package manager says so. What it means, and what can be done about it.

use crate::cui::{Align, B, FILL, Font, L, T, Ui, Variant, color, icon};
use crate::model::DeadSource;
use crate::pages::blocks::{card_title, panel, row_sep};
use crate::util::safe_arg;
use crate::{Confirm, Data, View, ask};

/// What it means for what is installed from it.
fn meaning(s: &DeadSource) -> String {
    let what = match s.packages.as_slice() {
        [] => "Anything installed from it".to_string(),
        [one] => one.clone(),
        [a, b] => format!("{a} and {b}"),
        [a, rest @ ..] => format!("{a} and {} more", rest.len()),
    };
    let stay = if s.packages.len() > 1 { "stay and work, but get" } else { "stays and works, but gets" };
    let mut reason = s.reason.chars();
    let first: String = reason.next().into_iter().flat_map(char::to_uppercase).collect();
    format!("{first}{}. {what} {stay} no updates from it.", reason.as_str())
}

pub(super) fn card(ui: &Ui, d: &Data, v: &mut View) {
    let Some(check) = &d.check.data else { return };
    let gone: Vec<&DeadSource> = check.plugins.iter().flat_map(|p| &p.result.sources).collect();
    if gone.is_empty() {
        return;
    }
    panel(ui, v.edge, |ui| {
        ui.row(L::new().w(FILL).pad_x(20.0).pad_top(18.0).pad_bottom(10.0), |ui| {
            let title = if gone.len() == 1 { "A source is gone" } else { "Sources that are gone" };
            card_title(ui, title, "Nothing is broken. But without its source an app stays on its version, also when a security fix comes out.");
        });
        for (k, s) in gone.iter().enumerate() {
            ui.id_scope(k, |ui| {
                row_sep(ui);
                row(ui, d, v, s);
            });
        }
        ui.gap(8.0);
    });
}

fn row(ui: &Ui, d: &Data, v: &mut View, s: &DeadSource) {
    ui.row(L::new().w(FILL).pad_x(20.0).pad_y(12.0).gap(12.0).align(Align::Start), |ui| {
        ui.column(L::new().pad_top(2.0), |ui| ui.icon(icon::TRIANGLE_ALERT, 16.0, color::WARNING));
        ui.column(L::new().w(FILL).gap(3.0), |ui| {
            ui.text(&s.name, T::new().font(Font::MEDIUM));
            ui.text(&meaning(s), T::new().size(12.5).color(color::TEXT_SECONDARY));
            if !s.off {
                let how = "You can switch it off in your system's own software settings.";
                ui.text(how, T::new().size(12.5).color(color::TEXT_MUTED));
            }
        });
        // Its one app, when that is on the Apps page: the same question as there.
        if let [one] = s.packages.as_slice()
            && let Some(app) = crate::apps::app_for_update(d.apps.data.as_ref(), "system", one)
            && ui.button("Uninstall", B::new().sm().variant(Variant::Ghost).disabled(d.job_busy()))
            && safe_arg(&app.id)
        {
            crate::apps::begin(v, app);
        }
        if s.off && ui.button("Turn off", B::new().sm().disabled(d.job_busy())) && safe_arg(&s.id) {
            v.ask(Confirm::SourceOff { id: s.id.clone(), name: s.name.clone() }, ask::source_off(&s.name));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_says_what_a_gone_source_means() {
        let mut s = DeadSource { reason: "its server does not exist any more".into(), ..DeadSource::default() };
        assert_eq!(
            meaning(&s),
            "Its server does not exist any more. Anything installed from it stays and works, but gets no updates from it."
        );
        s.packages = vec!["scrcpy".into()];
        assert!(meaning(&s).ends_with("scrcpy stays and works, but gets no updates from it."));
        s.packages = vec!["a".into(), "b".into(), "c".into()];
        assert!(meaning(&s).ends_with("a and 2 more stay and work, but get no updates from it."));
    }
}
