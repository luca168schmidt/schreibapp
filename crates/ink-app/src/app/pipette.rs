//! Pipette: Farbe von Strich, Text oder Bildpixel übernehmen.

use super::SchreibApp;
use crate::canvas::PageSlot;
use egui::{Pos2, Rect};
use ink_core::document::{ImageItem, Item, Page};
use ink_core::{Point, Rgba};

/// Farbe des obersten Elements unter `pt` (Toleranz `tol` in Punkt).
fn color_under(
    page: &Page,
    assets: &ink_core::asset::AssetTable,
    pt: Point,
    tol: f32,
) -> Option<Rgba> {
    // In Bildschirm-Reihenfolge (Text über Handschrift über Bildern).
    for item in page.items_top_down() {
        match item {
            Item::Stroke(s) => {
                if ink_core::eraser::touches(s, pt, tol) {
                    return Some(s.style.color);
                }
            }
            Item::Text(t) => {
                if item.bounds().contains(pt) {
                    return Some(t.color);
                }
            }
            Item::Image(img) => {
                if item.bounds().contains(pt)
                    && let Some(c) = image_pixel(img, assets, pt)
                {
                    return Some(c);
                }
            }
        }
    }
    None
}

/// Pixel des Bildes an der Seitenposition `pt` (oder `None` außerhalb/bei Fehlern).
fn image_pixel(img: &ImageItem, assets: &ink_core::asset::AssetTable, pt: Point) -> Option<Rgba> {
    let local = img.placement.inverse()?.apply(pt);
    if !(0.0..=1.0).contains(&local.x) || !(0.0..=1.0).contains(&local.y) {
        return None;
    }
    let [u0, v0, u1, v1] = img.crop;
    let u = u0 + (u1 - u0) * local.x;
    let v = v0 + (v1 - v0) * local.y;
    let asset = assets.get(&img.asset)?;
    let decoded = image::load_from_memory(&asset.data).ok()?.to_rgba8();
    let (w, h) = decoded.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    let x = ((u * w as f32) as u32).min(w - 1);
    let y = ((v * h as f32) as u32).min(h - 1);
    let [r, g, b, a] = decoded.get_pixel(x, y).0;
    (a > 0).then_some(Rgba::rgb(r, g, b))
}

impl SchreibApp {
    /// Pipette aktivieren: der nächste Tipp auf die Seite übernimmt die Farbe.
    pub(crate) fn start_color_pick(&mut self) {
        self.picking_color = true;
        self.set_status(
            "Pipette: auf Strich, Text oder Bild tippen".to_owned(),
            false,
        );
    }

    /// Farbe unter `screen` übernehmen und die Pipette beenden.
    pub(super) fn pick_color_at(&mut self, canvas: Rect, slots: &[PageSlot], screen: Pos2) {
        self.picking_color = false;
        let Some((page_idx, pt)) = self.tab.camera.hit_page(canvas, slots, screen) else {
            self.set_status("Pipette: keine Seite getroffen".to_owned(), false);
            return;
        };
        let tol = 4.0 * self.units_per_screen_pt();
        let found = self
            .tab
            .doc
            .pages
            .get(page_idx)
            .and_then(|p| color_under(p, &self.tab.doc.assets, pt, tol));
        match found {
            Some(c) => {
                let opaque = Rgba::rgb(c.r, c.g, c.b);
                crate::toolbar::set_color(self, opaque);
                self.own_colors.picked = Some(opaque);
                self.set_status(
                    format!("Farbe übernommen: #{:02X}{:02X}{:02X}", c.r, c.g, c.b),
                    false,
                );
            }
            None => self.set_status("Pipette: dort ist keine Farbe".to_owned(), false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ink_core::stroke::{Stroke, StrokePoint, StrokeStyle};

    #[test]
    fn picks_topmost_stroke_color() {
        let mut page = Page::default();
        let mk = |color: Rgba| {
            let mut s = Stroke::new(StrokeStyle {
                color,
                width: 2.0,
                ..Default::default()
            });
            s.push(StrokePoint::new(0.0, 10.0, 0.5), 0.0);
            s.push(StrokePoint::new(100.0, 10.0, 0.5), 0.0);
            Item::Stroke(s)
        };
        let red = Rgba::rgb(200, 0, 0);
        let blue = Rgba::rgb(0, 0, 200);
        page.active_layer_mut().items = vec![mk(red), mk(blue)];
        let assets = ink_core::asset::AssetTable::new();
        assert_eq!(
            color_under(&page, &assets, Point::new(50.0, 11.0), 3.0),
            Some(blue)
        );
        assert_eq!(
            color_under(&page, &assets, Point::new(50.0, 60.0), 3.0),
            None
        );
    }
}
