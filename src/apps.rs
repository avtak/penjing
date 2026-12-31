//! The built-in `github-release` plugin: apps with no repo behind them, one manifest each
//! (APPS.md). Runs as `penjing plugin-github-release <subcommand>` and answers PLUGINS.md.
//!
//! One file per job; this one only names them and what the rest of penjing uses:
//! - `manifest`: what an app's manifest says (APPS.md), where manifests are kept, and which of them count here.
//! - `exec`: starting other programs the one safe way: curl over https only, output in English, installs through PackageKit.
//! - `version`: version numbers: which is newer, and where one sits in a name or a link.
//! - `sources`: where new versions come from: one function per kind of source, each giving a `Release`.
//! - `apt_repo`: an apt repository as a source, checked from the signing key down to the file.
//! - `github`: GitHub: its API, an app's newest release, and finding the repository an app comes from.
//! - `assets`: file names of downloads: which one suits this computer, and what its name says.
//! - `presence`: what is on this computer: an app's installed version, whether it is open, and what its files say about it.
//! - `check`: is there an update, and may it be installed?
//! - `download`: downloading a release and checking it: no hash, no install.
//! - `install`: installing a release, and a file the user chose.
//! - `back`: going back to the version an app had before its last update.
//! - `swap`: putting a new install in an old one's place, without losing what the app or the user saved there.
//! - `menu`: an app's command in ~/.local/bin and its entry in the app menu.
//! - `draft`: `penjing add`: from a link or a file to a manifest the user looks at and saves.
//! - `archive`: looking into an archive, without unpacking it, to draft its manifest.
//! - `logo`: the best picture for an app where no menu entry names one: in its folder, or in its project on GitHub.
//! - `own_entry`: what an app says about itself for the menu: its picture and what its windows are called.
//! - `own`: what other parts of penjing ask about its apps: what it installed, where an app comes from, what a snapshot holds.
//! - `commands`: the plugin's subcommands (PLUGINS.md): list, check, running, update.

mod apt_repo;
mod archive;
mod assets;
mod back;
mod check;
mod commands;
mod download;
mod draft;
mod exec;
mod github;
mod install;
mod logo;
mod manifest;
mod menu;
mod own;
mod own_entry;
mod presence;
mod sources;
mod swap;
#[cfg(test)]
mod testing;
mod version;

pub use back::go_back;
pub use commands::main;
pub use draft::{Draft, add, save};
pub(crate) use exec::{cmd, guard_network, home, pkcon_ask, private_dir, run_text};
pub use github::{Found, find_source};
pub(crate) use github::{github_repo, readme, renamed_to};
pub(crate) use logo::{fetch_picture, project_logo, square_kind};
pub use manifest::{catalogue, manifest_path, user_manifests};
pub use own::{Origin, homepage, origin, own, project_of, recorded, same_project};
pub use version::version_in_url;
