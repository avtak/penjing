//! The installed apps, and what removing one would do.

use super::{b, n, on, os, s, v};
use serde::Deserialize;

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Apps {
    #[serde(deserialize_with = "v")]
    pub apps: Vec<AppRow>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct AppRow {
    #[serde(deserialize_with = "s")]
    pub id: String,
    #[serde(deserialize_with = "s")]
    pub name: String,
    /// system, flatpak, snap, appimage, penjing
    #[serde(deserialize_with = "s")]
    pub source: String,
    #[serde(deserialize_with = "s")]
    pub package: String,
    #[serde(deserialize_with = "os")]
    pub icon: Option<String>,
    #[serde(deserialize_with = "on")]
    pub bytes: Option<f64>,
    /// Installed or last updated; last used and GNOME's usage score (None where the desktop does not keep it).
    #[serde(deserialize_with = "on")]
    pub installed: Option<f64>,
    #[serde(deserialize_with = "on")]
    pub used: Option<f64>,
    #[serde(deserialize_with = "on")]
    pub usage: Option<f64>,
    /// The version `penjing go-back` would put back.
    #[serde(deserialize_with = "os")]
    pub back: Option<String>,
}

/// `penjing uninstall ID --dry-run --json`
#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Plan {
    #[serde(deserialize_with = "s")]
    pub id: String,
    #[serde(deserialize_with = "s")]
    pub name: String,
    /// packagekit, flatpak, snap or trash
    #[serde(deserialize_with = "s")]
    pub how: String,
    /// Why Penjing will not do it.
    #[serde(deserialize_with = "os")]
    pub refused: Option<String>,
    /// The app is removed with a password dialog.
    #[serde(deserialize_with = "b")]
    pub password: bool,
    #[serde(deserialize_with = "v")]
    pub removes: Vec<PlanItem>,
    #[serde(deserialize_with = "v")]
    pub leftovers: Vec<Leftover>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct PlanItem {
    #[serde(deserialize_with = "s")]
    pub name: String,
    /// app, unused (a dependency nothing else uses) or file
    #[serde(deserialize_with = "s")]
    pub role: String,
    #[serde(deserialize_with = "on")]
    pub bytes: Option<f64>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Leftover {
    /// The path from the home folder; what `--leftovers` takes.
    #[serde(deserialize_with = "s")]
    pub id: String,
    #[serde(deserialize_with = "s")]
    pub label: String,
    #[serde(deserialize_with = "n")]
    pub bytes: f64,
    /// Ticked at first: the engine is certain it is this app's own.
    #[serde(rename = "default", deserialize_with = "b")]
    pub ticked: bool,
    #[serde(deserialize_with = "s")]
    pub why: String,
}
