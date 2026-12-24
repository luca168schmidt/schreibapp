//! Bilder einfügen: Datei-Dialog, Ziehen ins Fenster, Zwischenablage.

use super::SchreibApp;
use super::lasso::Selection;
use crate::images;
use crate::settings::Tool;
use egui::{Pos2, Rect};
use ink_core::Point;
use ink_core::asset::Asset;
use ink_core::document::{ImageItem, Item};
use ink_core::history::{Change, Transaction};
use std::path::Path;

/// Pixel → Punkt bei 96 dpi (Bildschirmauflösung von Screenshots).
pub(crate) const PT_PER_PX: f32 = 0.75;

impl SchreibApp {
    /// „Bild einfügen …“ im Menü.
    pub(crate) fn insert_image_dialog(&mut self) {
        self.insert_image_dialog_at(None);
    }

    /// Bild wählen und bei `at` (Bildschirm) bzw. in der Mitte einfügen.
    pub(crate) fn insert_image_dialog_at(&mut self, at: Option<Pos2>) {
        let Some(path) = self
            .file_dialog()
            .add_filter("Bilder", &images::EXTENSIONS)
            .pick_file()
        else {
            return;
        };
        self.remember_dir(&path);
        self.insert_image_file(&path, at);
    }

    /// Bilddatei einfügen, bei `at` (Bildschirm) oder in der Mitte der Ansicht.
    pub(crate) fn insert_image_file(&mut self, path: &Path, at: Option<Pos2>) {
        if self.tab.is_placeholder() || self.show_library {
            self.set_status("Zum Einfügen eines Bildes zuerst eine Notiz öffnen", true);
            return;
        }
        let name = super::file_name_of(path, "Bild.png");
        let path = path.to_path_buf();
        self.begin_insert(name, at, PT_PER_PX, None, move || {
            std::fs::read(path)
                .map_err(|e| e.to_string())
                .and_then(images::prepare)
        });
    }

    /// Bild aus der Zwischenablage einfügen.
    pub(crate) fn paste_image(&mut self, img: &egui::ColorImage) {
        if self.tab.is_placeholder() || self.show_library {
            return;
        }
        // Mit der Geste kopierte PDF-Bereiche behalten ihre Größe.
        let pt_per_px = {
            let [w, h] = img.resolution();
            self.paste_pt_per_px(w, h)
        };
        let img = img.clone();
        self.begin_insert(
            "Zwischenablage.png".to_owned(),
            None,
            pt_per_px,
            None,
            move || images::prepare_color_image(&img),
        );
    }

    /// Zielseite und -punkt eines neuen Bildes: unter `at` (Bildschirm), sonst
    /// die Mitte des sichtbaren Teils der aktuellen Seite.
    pub(super) fn insert_target(&self, at: Option<Pos2>) -> Option<(usize, Point)> {
        let canvas = self.last_canvas;
        let slots = self.tab.slots();
        let hit = at
            .filter(|p| canvas.contains(*p))
            .and_then(|p| self.tab.camera.hit_page(canvas, &slots, p));
        match hit {
            Some(h) => Some(h),
            None => {
                let idx = self
                    .tab
                    .current_page
                    .min(self.tab.doc.pages.len().saturating_sub(1));
                let slot = slots.get(idx)?;
                let c = if canvas.width() > 0.0 {
                    let cam = self.tab.camera;
                    let on_screen = Rect::from_min_max(
                        cam.doc_to_screen(canvas, slot.rect.min),
                        cam.doc_to_screen(canvas, slot.rect.max),
                    );
                    cam.page_point(canvas, slot, visible_center(canvas, on_screen))
                } else {
                    Point::new(slot.rect.width() * 0.5, slot.rect.height() * 0.3)
                };
                Some((idx, c))
            }
        }
    }

    /// Fügt ein aufbereitetes Bild ein (`target`: Seite und Mitte) und wählt es
    /// aus; `pt_per_px` gibt die natürliche Größe an. `true`, wenn es eingefügt wurde.
    pub(super) fn insert_prepared(
        &mut self,
        asset: Asset,
        px: [u32; 2],
        target: Option<(usize, Point)>,
        pt_per_px: f32,
    ) -> bool {
        self.commit_stroke();
        self.end_erase();
        self.lasso_up();
        let Some((page_idx, center)) = target.or_else(|| self.insert_target(None)) else {
            return false;
        };
        let canvas = self.last_canvas;
        let Some(page) = self.tab.doc.pages.get(page_idx) else {
            return false;
        };
        let (pw, ph) = page.size.dimensions();
        // Natürliche Größe, aber höchstens 60 % der Seitenbreite bzw. der sichtbaren Höhe.
        let visible_h = if canvas.height() > 0.0 {
            canvas.height() * self.units_per_screen_pt()
        } else {
            ph
        };
        let aspect = px[1].max(1) as f32 / px[0].max(1) as f32;
        let width = fit_width(px, pt_per_px, pw, visible_h);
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

        let asset = self.tab.doc.add_asset(asset);
        let item = ImageItem::new(asset, px, center, width);
        let id = item.id;
        let Some(page) = self.tab.doc.pages.get(page_idx) else {
            return false;
        };
        let Some(layer) = page.layers.last() else {
            return false;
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
                true
            }
            Err(e) => {
                self.set_status(format!("Bild konnte nicht eingefügt werden: {e}"), true);
                false
            }
        }
    }
}

/// Mitte des sichtbaren Teils einer Seite (Bildschirm-Punkte); ist die Seite
/// gar nicht zu sehen, die Mitte der Fläche.
pub(crate) fn visible_center(canvas: Rect, page_on_screen: Rect) -> Pos2 {
    let visible = canvas.intersect(page_on_screen);
    if visible.is_positive() {
        visible.center()
    } else {
        canvas.center()
    }
}

/// Breite eines eingefügten Bildes in Punkt: natürliche Größe, aber höchstens
/// 60 % der Seitenbreite bzw. der sichtbaren Höhe, mindestens 24 pt.
pub(crate) fn fit_width(px: [u32; 2], pt_per_px: f32, page_w: f32, visible_h: f32) -> f32 {
    let aspect = px[1].max(1) as f32 / px[0].max(1) as f32;
    let mut width = (px[0] as f32 * pt_per_px).min(page_w * 0.6);
    if width * aspect > visible_h * 0.6 {
        width = visible_h * 0.6 / aspect;
    }
    width.max(24.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Vec2;

    #[test]
    fn placement_uses_visible_part_of_the_page() {
        let canvas = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));
        // Seite füllt die Fläche: Mitte der Fläche.
        let big = Rect::from_min_size(Pos2::new(-100.0, -500.0), Vec2::new(1000.0, 2000.0));
        assert_eq!(visible_center(canvas, big), Pos2::new(400.0, 300.0));
        // Seite nur unten sichtbar (nach oben gescrollt): Mitte dieses Streifens.
        let low = Rect::from_min_size(Pos2::new(100.0, 400.0), Vec2::new(600.0, 900.0));
        assert_eq!(visible_center(canvas, low), Pos2::new(400.0, 500.0));
        // Seite außerhalb: Mitte der Fläche.
        let gone = Rect::from_min_size(Pos2::new(0.0, 700.0), Vec2::new(600.0, 900.0));
        assert_eq!(visible_center(canvas, gone), Pos2::new(400.0, 300.0));
    }

    #[test]
    fn inserted_images_fit_page_and_view() {
        // Klein: natürliche Größe (200 px bei 0,75 pt/px = 150 pt).
        assert_eq!(fit_width([200, 100], PT_PER_PX, 595.0, 800.0), 150.0);
        // Bildschirmfoto bei 150 %: 0,5 pt je Pixel.
        assert_eq!(fit_width([600, 300], PT_PER_PX / 1.5, 595.0, 800.0), 300.0);
        // Breit: höchstens 60 % der Seitenbreite.
        assert!((fit_width([4000, 1000], PT_PER_PX, 595.0, 800.0) - 357.0).abs() < 0.01);
        // Hoch: höchstens 60 % der sichtbaren Höhe.
        assert!((fit_width([100, 2000], PT_PER_PX, 595.0, 800.0) - 24.0).abs() < 0.01);
        assert!((fit_width([500, 1000], PT_PER_PX, 595.0, 800.0) - 240.0).abs() < 0.01);
    }
}
