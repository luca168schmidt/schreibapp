//! Bilder einfügen: Datei-Dialog, Ziehen ins Fenster, Zwischenablage.

use super::SchreibApp;
use super::lasso::Selection;
use crate::images::{self, Prepared};
use crate::settings::Tool;
use egui::Pos2;
use ink_core::Point;
use ink_core::asset::Asset;
use ink_core::document::{ImageItem, Item};
use ink_core::history::{Change, Transaction};
use std::path::Path;

/// Pixel → Punkt bei 96 dpi (Bildschirmauflösung von Screenshots).
const PT_PER_PX: f32 = 0.75;

impl SchreibApp {
    /// „Bild einfügen …“ im Menü.
    pub(crate) fn insert_image_dialog(&mut self) {
        let Some(path) = self
            .file_dialog()
            .add_filter("Bilder", &images::EXTENSIONS)
            .pick_file()
        else {
            return;
        };
        self.remember_dir(&path);
        self.insert_image_file(&path, None);
    }

    /// Bilddatei einfügen, bei `at` (Bildschirm) oder in der Mitte der Ansicht.
    pub(crate) fn insert_image_file(&mut self, path: &Path, at: Option<Pos2>) {
        if self.tab.is_placeholder() || self.show_library {
            self.set_status("Zum Einfügen eines Bildes zuerst eine Notiz öffnen", true);
            return;
        }
        let name = super::file_name_of(path, "Bild.png");
        match std::fs::read(path)
            .map_err(|e| e.to_string())
            .and_then(images::prepare)
        {
            Ok(p) => self.insert_prepared(&name, p, at),
            Err(e) => self.set_status(format!("Bild konnte nicht eingefügt werden: {e}"), true),
        }
    }

    /// Bild aus der Zwischenablage einfügen.
    pub(crate) fn paste_image(&mut self, img: &egui::ColorImage) {
        if self.tab.is_placeholder() || self.show_library {
            return;
        }
        match images::prepare_color_image(img) {
            Ok(p) => self.insert_prepared("Zwischenablage.png", p, None),
            Err(e) => self.set_status(format!("Bild konnte nicht eingefügt werden: {e}"), true),
        }
    }

    fn insert_prepared(&mut self, name: &str, p: Prepared, at: Option<Pos2>) {
        self.commit_stroke();
        self.end_erase();
        self.lasso_up();
        let canvas = self.last_canvas;
        let slots = crate::canvas::layout_pages(&self.tab.doc);
        // Zielseite und -punkt: unter dem Zeiger, sonst Mitte der Ansicht auf der aktuellen Seite.
        let hit = at
            .filter(|p| canvas.contains(*p))
            .and_then(|p| self.tab.camera.hit_page(canvas, &slots, p));
        let (page_idx, center) = match hit {
            Some(h) => h,
            None => {
                let idx = self
                    .tab
                    .current_page
                    .min(self.tab.doc.pages.len().saturating_sub(1));
                let Some(slot) = slots.get(idx) else { return };
                let c = if canvas.width() > 0.0 {
                    self.tab.camera.page_point(canvas, slot, canvas.center())
                } else {
                    Point::new(slot.rect.width() * 0.5, slot.rect.height() * 0.3)
                };
                (idx, c)
            }
        };
        let Some(page) = self.tab.doc.pages.get(page_idx) else {
            return;
        };
        let (pw, ph) = page.size.dimensions();
        // Natürliche Größe, aber höchstens 60 % der Seitenbreite bzw. der sichtbaren Höhe.
        let visible_h = if canvas.height() > 0.0 {
            canvas.height() * self.units_per_screen_pt()
        } else {
            ph
        };
        let aspect = p.px[1].max(1) as f32 / p.px[0].max(1) as f32;
        let mut width = (p.px[0] as f32 * PT_PER_PX).min(pw * 0.6);
        if width * aspect > visible_h * 0.6 {
            width = visible_h * 0.6 / aspect;
        }
        let width = width.max(24.0);
        // Ganz auf der Seite halten.
        let half = Point::new(width * 0.5, width * aspect * 0.5);
        let center = Point::new(
            center
                .x
                .clamp(half.x.min(pw * 0.5), (pw - half.x).max(pw * 0.5)),
            center
                .y
                .clamp(half.y.min(ph * 0.5), (ph - half.y).max(ph * 0.5)),
        );

        let asset = self
            .tab
            .doc
            .add_asset(Asset::new(p.kind, name.to_owned(), p.data));
        let item = ImageItem::new(asset, p.px, center, width);
        let id = item.id;
        let Some(page) = self.tab.doc.pages.get(page_idx) else {
            return;
        };
        let Some(layer) = page.layers.last() else {
            return;
        };
        let tx = Transaction::new(vec![Change::InsertItems {
            page: page.id,
            layer: layer.id,
            at: layer.items.len(),
            items: vec![Item::Image(item)],
        }]);
        match self.tab.history.execute(&mut self.tab.doc, tx) {
            Ok(pages) => {
                self.invalidate(&pages);
                self.tab.dirty = true;
                // Gleich auswählen, damit es verschoben/skaliert/zugeschnitten werden kann.
                if self.settings.tool != Tool::Lasso {
                    self.settings.tool = Tool::Lasso;
                    self.settings_changed();
                }
                self.tab.selection = Some(Selection {
                    page: page_idx,
                    ids: [id].into_iter().collect(),
                });
                self.set_status("Bild eingefügt", false);
            }
            Err(e) => self.set_status(format!("Bild konnte nicht eingefügt werden: {e}"), true),
        }
    }
}
