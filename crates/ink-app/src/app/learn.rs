//! Lernen: Klebeband aufdecken/zudecken und Haftnotizen.

use super::SchreibApp;
use crate::canvas::PageSlot;
use egui::{Pos2, Rect};
use ink_core::document::{Item, TextItem};
use ink_core::{ItemId, Point, Rgba};

/// Farben für Haftnotizen (Gelb, Rosa, Grün, Blau).
pub(crate) const NOTE_COLORS: [(&str, Rgba); 4] = [
    ("Gelb", Rgba::rgb(0xFF, 0xF1, 0x9C)),
    ("Rosa", Rgba::rgb(0xFF, 0xC9, 0xDE)),
    ("Grün", Rgba::rgb(0xC8, 0xF0, 0xC0)),
    ("Blau", Rgba::rgb(0xC6, 0xE2, 0xFF)),
];

/// Oberstes zugedecktes Klebeband unter `pt`.
fn covered_tape_at(
    items: impl Iterator<Item = (ItemId, bool, bool)>,
    revealed: &std::collections::HashSet<ItemId>,
) -> Option<ItemId> {
    items
        .filter(|(id, is_tape, hit)| *is_tape && *hit && !revealed.contains(id))
        .map(|(id, ..)| id)
        .last()
}

impl SchreibApp {
    /// Antippen eines zugedeckten Klebebands deckt es auf (`true` = Eingabe verbraucht).
    pub(super) fn tap_tape(&mut self, canvas: Rect, slots: &[PageSlot], screen: Pos2) -> bool {
        let Some((page_idx, pt)) = self.tab.camera.hit_page(canvas, slots, screen) else {
            return false;
        };
        let Some(page) = self.tab.doc.pages.get(page_idx) else {
            return false;
        };
        let hit = covered_tape_at(
            page.visible_items().map(|it| match it {
                Item::Text(t) => (t.id, t.tape, t.contains(pt)),
                other => (other.id(), false, false),
            }),
            &self.revealed_tapes,
        );
        match hit {
            Some(id) => {
                self.revealed_tapes.insert(id);
                self.cover_revealed(page_idx, id);
                true
            }
            None => false,
        }
    }

    /// Lernmodus: alle Klebebänder wieder zudecken.
    pub(crate) fn cover_all_tapes(&mut self) {
        self.revealed_tapes.clear();
        self.clear_cover_pending();
        self.set_status("Alle Klebebänder zugedeckt", false);
    }

    /// Alle Klebebänder der aktuellen Notiz aufdecken.
    pub(crate) fn reveal_all_tapes(&mut self) {
        self.clear_cover_pending();
        for page in &self.tab.doc.pages {
            for it in page.visible_items() {
                if let Item::Text(t) = it
                    && t.tape
                {
                    self.revealed_tapes.insert(t.id);
                }
            }
        }
    }

    /// Haftnotiz in die Mitte der Ansicht setzen.
    pub(crate) fn insert_sticky_note(&mut self, color: Rgba) {
        let note = TextItem::sticky_note("Notiz".to_owned(), 12.0, 150.0, color, Point::ZERO);
        self.insert_items_centered(&[Item::Text(note)], Vec::new(), "Haftnotiz");
        self.set_status(
            "Haftnotiz eingefügt – mit dem Text-Werkzeug antippen und schreiben",
            false,
        );
    }

    /// Untermenü „Lernen“ im ⋯-Menü. `true` = Menü schließen.
    pub(crate) fn learn_menu(&mut self, ui: &mut egui::Ui) -> bool {
        let mut close = false;
        crate::menu_ui::menu_button(ui, "Lernen", |ui| {
            ui.label(egui::RichText::new("Haftnotiz einfügen").small().weak());
            ui.horizontal(|ui| {
                for (name, c) in NOTE_COLORS {
                    let fill = egui::Color32::from_rgb(c.r, c.g, c.b);
                    if ui
                        .add(
                            egui::Button::new("")
                                .fill(fill)
                                .min_size(egui::vec2(40.0, 30.0)),
                        )
                        .on_hover_text(name)
                        .clicked()
                    {
                        self.insert_sticky_note(c);
                        close = true;
                    }
                }
            });
            ui.separator();
            crate::menu_ui::note(
                ui,
                egui::RichText::new("Klebeband: mit dem Lasso auswählen, dann Klebeband-Symbol")
                    .small(),
            );
            if ui.button("Alle Klebebänder zudecken").clicked() {
                self.cover_all_tapes();
                close = true;
            }
            if ui.button("Alle aufdecken").clicked() {
                self.reveal_all_tapes();
                close = true;
            }
            ui.separator();
            if self.cover_menu_items(ui) {
                close = true;
            }
            ui.separator();
            if ui
                .button("Strich-Replay dieser Seite")
                .on_hover_text("Seite Strich für Strich nachspielen")
                .clicked()
            {
                self.start_replay();
                close = true;
            }
        });
        close
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tap_reveals_topmost_covered_tape_only() {
        let a = ItemId::new();
        let b = ItemId::new();
        let mut revealed = std::collections::HashSet::new();
        let items = || vec![(a, true, true), (b, true, true)].into_iter();
        assert_eq!(covered_tape_at(items(), &revealed), Some(b));
        revealed.insert(b);
        assert_eq!(covered_tape_at(items(), &revealed), Some(a));
        revealed.insert(a);
        assert_eq!(covered_tape_at(items(), &revealed), None);
        // Kein Klebeband oder nicht getroffen.
        assert_eq!(
            covered_tape_at(
                vec![(a, false, true), (b, true, false)].into_iter(),
                &Default::default()
            ),
            None
        );
    }
}
