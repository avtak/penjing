//! Add an app, for one on Flathub: who makes it, whether Flathub verified them, what the app may use, and Install.
//! The words are the engine's (`penjing add LINK --json`); this only shows them.

use crate::add::field;
use crate::cui::{Align, B, Color, ControlSize, FILL, Font, L, T, Tone, Ui, Variant, color, icon, px};
use crate::model::{b, on, os, s, vs};
use crate::util::{human, safe_arg, visible};
use crate::{Cmd, Confirm, View, ask};
use serde::Deserialize;

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct FlathubApp {
    #[serde(deserialize_with = "s")]
    pub id: String,
    #[serde(deserialize_with = "s")]
    pub name: String,
    #[serde(deserialize_with = "s")]
    pub about: String,
    #[serde(deserialize_with = "s")]
    pub by: String,
    /// What Flathub checked: a web address or an account. None: it has not checked who publishes the app.
    #[serde(deserialize_with = "os")]
    pub verified: Option<String>,
    #[serde(deserialize_with = "b")]
    pub open_source: bool,
    #[serde(deserialize_with = "s")]
    pub license: String,
    #[serde(deserialize_with = "s")]
    pub version: String,
    #[serde(deserialize_with = "on")]
    pub size: Option<f64>,
    #[serde(deserialize_with = "s")]
    pub runtime: String,
    #[serde(deserialize_with = "vs")]
    pub access: Vec<String>,
    #[serde(deserialize_with = "s")]
    pub page: String,
    #[serde(deserialize_with = "b")]
    pub installed: bool,
    /// Why Penjing does not install it here.
    #[serde(deserialize_with = "os")]
    pub blocked: Option<String>,
}

impl FlathubApp {
    fn maker(&self) -> String {
        match &self.verified {
            Some(who) => format!("{} (Flathub checked {})", visible(&self.by), visible(who)),
            None => format!("{} (as the page says; Flathub has not checked it)", visible(&self.by)),
        }
    }

    fn download(&self) -> String {
        let size = self.size.map_or_else(|| "size not known".into(), human);
        let runtime = visible(&self.runtime);
        // "GNOME Application Platform version 51": GNOME 51 says the same.
        let runtime = runtime.replace(" Application Platform version", "").replace(" Platform version", "");
        if runtime.is_empty() { size } else { format!("{size}, more if {runtime} is not here yet") }
    }

    fn version_and_license(&self) -> String {
        let open = if self.open_source { ", open source" } else { "" };
        format!("{} ({}{open})", visible(&self.version), visible(&self.license))
    }

    /// Only Flathub's own page goes to the engine as an argument, never something it could read as an option.
    fn installable(&self) -> bool {
        !self.installed
            && self.blocked.is_none()
            && safe_arg(&self.page)
            && self.page.strip_prefix("https://flathub.org/apps/").is_some_and(|id| !id.is_empty() && id == self.id)
    }
}

/// `picture` draws the app's logo.
pub fn card(ui: &Ui, a: &FlathubApp, edge: Color, notes: bool, picture: impl FnOnce(&Ui), q: &mut Vec<Cmd>) {
    crate::pages::inset(ui, edge, L::new().w(FILL).pad(18.0).gap(10.0), |ui| {
        ui.row(L::new().w(FILL).gap(10.0).align(Align::Center), |ui| {
            picture(ui);
            ui.text(&visible(&a.name), T::new().font(Font::MEDIUM).size(17.0));
            ui.spacer();
            if a.verified.is_some() {
                ui.badge("Verified on Flathub", Some(icon::CIRCLE_CHECK), ControlSize::Sm, Tone::Neutral);
            } else {
                ui.badge("Not verified", Some(icon::TRIANGLE_ALERT), ControlSize::Sm, Tone::Warning);
            }
            if a.page.starts_with("https://flathub.org/")
                && ui.icon_button(
                    icon::EXTERNAL_LINK,
                    B::new().sm().variant(Variant::Ghost).tooltip("Its page on Flathub"),
                )
            {
                q.push(Cmd::MoreInfo { appstream: None, homepage: Some(a.page.clone()) });
            }
        });
        let can: Vec<String> = a.access.iter().map(|x| visible(x)).collect();
        let can = if can.is_empty() { "Nothing outside its sandbox".into() } else { can.join("\n") };
        // As tall as its lines, less in a short window: the button below stays in sight.
        let lines: usize = can.lines().map(|l| 1 + l.chars().count() / 68).sum();
        let room = ui.viewport().1 - if notes { 460.0 } else { 400.0 };
        let fade = Some(ui.token_color(crate::cui::Token::SurfaceRaised));
        ui.scroll_fade("add-flathub", px((lines as f32 * 19.0 + 120.0).min(room).max(110.0)), 10.0, fade, |ui| {
            ui.text(&visible(&a.about), T::new().size(13.0).color(color::TEXT_SECONDARY));
            field(ui, "Made by", &a.maker(), false);
            field(ui, "Version", &a.version_and_license(), false);
            field(ui, "Download", &a.download(), false);
            field(ui, "It can use", &can, false);
        });
    });
    let say = match &a.blocked {
        _ if a.installed => format!("{} is installed already. It updates with Flatpak apps.", visible(&a.name)),
        Some(why) => visible(why),
        None if a.verified.is_none() => {
            "Flathub has not checked who publishes this app. Install it only if you trust where you found the link."
                .into()
        }
        None => "Penjing installs it from Flathub. It then updates with Flatpak apps.".into(),
    };
    ui.text(&say, T::new().size(12.5).color(color::TEXT_SECONDARY));
}

/// The dialog's buttons for it: true when Install was pressed.
pub fn buttons(ui: &Ui, a: &FlathubApp, busy: bool) -> bool {
    let mut go = false;
    if a.installable() {
        ui.dialog_footer(|ui| {
            go = ui.button("Install", B::new().variant(Variant::Primary).icon(icon::DOWNLOAD).disabled(busy));
        });
    }
    go
}

/// The question comes on top of the dialog; Install closes both, Cancel leaves the dialog open.
pub fn ask_install(v: &mut View, a: &FlathubApp) {
    let name = visible(&a.name);
    let words = ask::flathub(&name, a.verified.is_some());
    v.ask(Confirm::Flathub { page: a.page.clone(), name }, words);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::added::Added;
    use crate::model::parse;

    fn riff() -> FlathubApp {
        let j = r#"{"id":"dev.diegovsky.Riff","installed":false,"notes":["n"],"flathub":{"id":"dev.diegovsky.Riff","name":"Riff",
            "about":"Stream","by":"Diego Augusto","verified":"diegovsky.dev","open_source":true,"license":"MIT","version":"26.12",
            "size":29710333,"runtime":"GNOME 51","access":["The internet"],"page":"https://flathub.org/apps/dev.diegovsky.Riff",
            "installed":false,"blocked":null}}"#;
        let a: Added = parse(j.as_bytes()).unwrap();
        assert!(a.toml.is_empty() && a.repo.is_none() && a.error.is_none());
        a.flathub.unwrap()
    }

    #[test]
    fn an_unverified_maker_is_called_so() {
        let mut a = riff();
        assert_eq!(a.maker(), "Diego Augusto (Flathub checked diegovsky.dev)");
        a.verified = None;
        assert!(a.maker().contains("has not checked"));
        assert!(a.download().contains("GNOME 51"));
        assert_eq!(a.version_and_license(), "26.12 (MIT, open source)");
    }

    #[test]
    fn only_flathubs_own_page_can_be_installed() {
        let a = riff();
        assert!(a.installable());
        for page in ["https://example.com/apps/dev.diegovsky.Riff", "--write", "https://flathub.org/apps/org.other.App"]
        {
            assert!(!FlathubApp { page: page.into(), ..a.clone() }.installable(), "{page}");
        }
        assert!(!FlathubApp { installed: true, ..a.clone() }.installable());
        assert!(!FlathubApp { blocked: Some("ended".into()), ..a }.installable());
    }
}
