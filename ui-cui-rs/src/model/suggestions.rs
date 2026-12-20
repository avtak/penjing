//! Apps suggested to the user, as the engine prints them.

use super::{b, n, s, v, vs};
use serde::Deserialize;

/// `penjing suggestions --json`: apps suggested (by an agent, through MCP) and waiting for the user.
#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Suggestions {
    #[serde(deserialize_with = "v")]
    pub suggestions: Vec<Suggestion>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Suggestion {
    #[serde(deserialize_with = "s")]
    pub id: String,
    /// The link as the agent gave it.
    #[serde(deserialize_with = "s")]
    pub link: String,
    /// agent, window or cli
    #[serde(deserialize_with = "s")]
    pub by: String,
    #[serde(deserialize_with = "n")]
    pub unix: f64,
    #[serde(deserialize_with = "s")]
    pub name: String,
    /// app or repository
    #[serde(deserialize_with = "s")]
    pub kind: String,
    /// Where updates would come from, and who publishes it, as the engine read them from the source.
    #[serde(deserialize_with = "s")]
    pub source: String,
    #[serde(deserialize_with = "s")]
    pub owner: String,
    #[serde(deserialize_with = "s")]
    pub owner_link: String,
    #[serde(deserialize_with = "b")]
    pub installed: bool,
    #[serde(deserialize_with = "vs")]
    pub notes: Vec<String>,
}
