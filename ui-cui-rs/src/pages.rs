//! The sections, one file each. Drawing reads `Data`, keeps its own state in
//! `View`, and queues what it wants done (`View::job`, `View::act`, `View::read`, ...).

mod backup;
mod battery;
mod blocks;
mod checks;
mod cleanup;
mod dead_sources;
mod find;
mod git;
mod history;
mod memory;
mod projects;
mod startup;
mod updates;

pub use backup::backup;
pub use battery::battery;
pub use blocks::{
    CARD_RADIUS, card_title, command_line, glass, inset, muted, panel, row_text, secondary, size_text, title_block,
};
pub use checks::health;
pub use cleanup::{CLEAN_SORTS, cleanup};
pub use find::{Find, search_bar, search_field};
pub use history::{history, history_reads};
pub use memory::memory;
pub use projects::projects;
pub use startup::startup;
pub use updates::updates;
