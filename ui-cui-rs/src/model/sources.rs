//! A package source that is gone, as the check prints it (plugins/system/dead_sources.py).

use super::{b, n, s, vs};
use serde::Deserialize;

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct DeadSource {
    #[serde(deserialize_with = "s")]
    pub id: String,
    #[serde(deserialize_with = "s")]
    pub name: String,
    /// Why Penjing says so: "COPR has no project zeno/scrcpy any more".
    #[serde(deserialize_with = "s")]
    pub reason: String,
    /// The first time it was not there (Unix seconds).
    #[serde(deserialize_with = "n")]
    pub since: f64,
    /// What is installed from it, as far as the package manager knows.
    #[serde(deserialize_with = "vs")]
    pub packages: Vec<String>,
    /// Whether Penjing can switch it off here.
    #[serde(deserialize_with = "b")]
    pub off: bool,
}
