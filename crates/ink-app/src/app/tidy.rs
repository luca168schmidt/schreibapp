//! „Handschrift aufräumen“ für die Lasso-Auswahl (ein Undo-Schritt).

use super::SchreibApp;

impl SchreibApp {
    /// Enthält die Auswahl Striche, die aufgeräumt werden können?
    pub(crate) fn selection_has_writing(&self) -> bool {
        let Some(sel) = &self.tab.selection else {
            return false;
        };
        self.tab.doc.pages.get(sel.page).is_some_and(|page| {
            page.visible_items()
                .filter(|it| sel.ids.contains(&it.id()))
                .filter_map(ink_core::document::Item::as_stroke)
                .filter(|s| {
                    s.style.fill.is_none()
                        && s.curve.is_none()
                        && s.style.pen != ink_core::PenKind::Highlighter
                })
                .nth(1)
                .is_some()
        })
    }

    /// Ausgewählte Schrift gerade ausrichten und gleichmäßiger machen.
    pub(crate) fn tidy_selection(&mut self) {
        self.lasso_up();
        let Some(sel) = &self.tab.selection else {
            return;
        };
        let Some(page) = self.tab.doc.pages.get(sel.page) else {
            return;
        };
        let (tx, ids) = ink_core::tidy::tidy_items(page, &sel.ids);
        if tx.changes.is_empty() {
            self.set_status("Schrift ist schon gerade", false);
            return;
        }
        let page_idx = sel.page;
        self.execute_with_selection(tx, page_idx, ids, "Aufräumen");
        self.set_status(
            "Handschrift aufgeräumt – Rückgängig stellt das Original her",
            false,
        );
    }
}
