//! The search field over a list, and the keys that go to it.

use crate::cui::{Align, FILL, L, Ui, icon};

/// Ctrl+F: the page's search field takes the keyboard. CUI focuses a field only when the field is made
/// (`autofocus`), so each Ctrl+F gives the fields a new id; the text is kept on our side and stays.
#[derive(Default, Clone, Copy, Debug)]
pub struct Find {
    generation: u32,
    now: bool,
}

impl Find {
    /// Ctrl+F was pressed: the search field drawn this frame takes the keyboard.
    pub fn ask(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.now = true;
    }
    /// The end of the frame: a page without a search field does not hand the request to the next page.
    pub fn done(&mut self) {
        self.now = false;
    }
}

/// A page's search field (Ctrl+F focuses it).
pub fn search_field(ui: &Ui, find: Find, id: &str, buf: &mut crate::cui::TextBuf, hint: &str) {
    let o = crate::cui::InputOpts {
        placeholder: Some(hint),
        icon: Some(icon::SEARCH),
        autofocus: find.now,
        ..Default::default()
    };
    ui.input(&format!("{id}-search-{}", find.generation), buf, o);
}

/// A search field that fills the row, and the list's order beside it.
pub fn search_bar(
    ui: &Ui,
    find: Find,
    id: &str,
    buf: &mut crate::cui::TextBuf,
    hint: &str,
    sorts: &[&str],
    sort: &mut usize,
) {
    ui.row(L::new().w(FILL).gap(10.0).align(Align::Center), |ui| {
        ui.column(L::new().w(FILL), |ui| search_field(ui, find, id, buf, hint));
        if ui.select(&format!("{id}-sort"), sorts, sort, Some(150.0)) {
            crate::look::save_sort(&format!("{id}_sort"), *sort);
        }
    });
}
