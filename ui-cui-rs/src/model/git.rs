//! The git state of the projects, as `penjing projects git --json` prints it (plugins/projects/repos.py).

use super::{n, on, os, s, v};
use serde::Deserialize;

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct GitStates {
    #[serde(deserialize_with = "v")]
    pub repos: Vec<GitState>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct GitState {
    #[serde(deserialize_with = "s")]
    pub path: String,
    /// None: no branch is checked out.
    #[serde(deserialize_with = "os")]
    pub branch: Option<String>,
    /// The server's branch it follows: "origin/main".
    #[serde(deserialize_with = "os")]
    pub upstream: Option<String>,
    /// Commits no server has, and the server's that are not here; as far as git last heard.
    #[serde(deserialize_with = "n")]
    pub ahead: f64,
    #[serde(deserialize_with = "n")]
    pub behind: f64,
    /// Files that are changed, and files or folders git does not know yet.
    #[serde(deserialize_with = "n")]
    pub changed: f64,
    #[serde(deserialize_with = "n")]
    pub new: f64,
    #[serde(deserialize_with = "n")]
    pub conflicts: f64,
    #[serde(deserialize_with = "os")]
    pub remote: Option<String>,
    /// "GitHub" and the project's page there, for the hosts Penjing knows.
    #[serde(deserialize_with = "os")]
    pub host: Option<String>,
    #[serde(deserialize_with = "os")]
    pub web: Option<String>,
    /// When its server was asked last (Unix seconds).
    #[serde(deserialize_with = "on")]
    pub fetched: Option<f64>,
    #[serde(deserialize_with = "os")]
    pub error: Option<String>,
}

impl GitState {
    pub fn not_committed(&self) -> f64 {
        self.changed + self.new
    }

    /// Commits to push: only where there is a server to push to.
    pub fn to_push(&self) -> f64 {
        if self.remote.is_some() { self.ahead } else { 0.0 }
    }
}
