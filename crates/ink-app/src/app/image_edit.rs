//! Bilder bearbeiten: frei zuschneiden (Bereich mit dem Lasso umfahren),
//! in 90°-Schritten drehen und den Hintergrund entfernen.
//!
//! Zuschneiden und Hintergrund-Entfernen erzeugen ein neues PNG-Asset (das
//! alte bleibt im Dokument, damit Rückgängig es wieder zeigt); das Bild wird
//! per `ReplaceItem` als ein Undo-Schritt ersetzt. Alles lokal.

use super::SchreibApp;
use ink_core::asset::{Asset, AssetKind};
use ink_core::document::ImageItem;
use ink_core::history::{Change, Transaction};
use ink_core::selection::Affine;
use ink_core::{Item, ItemId, Point};
use std::collections::VecDeque;

/// Standard-Toleranz beim Entfernen des Hintergrunds (Anteil des Farbraums).
const DEFAULT_TOLERANCE: f32 = 0.15;

#[derive(Debug)]
pub(crate) struct ImageEdit {
    /// Frei zuschneiden ist scharf: das nächste Lasso schneidet dieses Bild
    /// (Seite, Element) zu, statt auszuwählen.
    free_crop: Option<(usize, ItemId)>,
    /// Farbtoleranz für „Hintergrund entfernen“ (0–1).
    tolerance: f32,
}

impl Default for ImageEdit {
    fn default() -> Self {
        Self {
            free_crop: None,
            tolerance: DEFAULT_TOLERANCE,
        }
    }
}

/// Abstand zweier Farben (RGB, euklidisch) als Anteil des größten Abstands.
fn color_distance(a: [u8; 4], b: [u8; 4]) -> f32 {
    let d = |i: usize| f32::from(a[i]) - f32::from(b[i]);
    (d(0) * d(0) + d(1) * d(1) + d(2) * d(2)).sqrt() / (255.0 * 3f32.sqrt())
}

/// Häufigste Randfarbe (auf 5 Bit je Kanal gerundet), als Mittel ihrer Pixel.
fn border_color(img: &image::RgbaImage) -> Option<[u8; 4]> {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    let mut buckets: std::collections::HashMap<u16, (u32, [u64; 3])> =
        std::collections::HashMap::new();
    let mut add = |p: [u8; 4]| {
        if p[3] < 128 {
            return;
        }
        let key = (u16::from(p[0] >> 3) << 10) | (u16::from(p[1] >> 3) << 5) | u16::from(p[2] >> 3);
        let e = buckets.entry(key).or_insert((0, [0; 3]));
        e.0 += 1;
        for (sum, c) in e.1.iter_mut().zip(p) {
            *sum += u64::from(c);
        }
    };
    for x in 0..w {
        add(img.get_pixel(x, 0).0);
        add(img.get_pixel(x, h - 1).0);
    }
    for y in 0..h {
        add(img.get_pixel(0, y).0);
        add(img.get_pixel(w - 1, y).0);
    }
    let (n, sum) = buckets.into_values().max_by_key(|(n, _)| *n)?;
    let avg = |i: usize| u8::try_from(sum[i] / u64::from(n.max(1))).unwrap_or(255);
    Some([avg(0), avg(1), avg(2), 255])
}

/// Entfernt den Hintergrund: Flood-Fill von allen Randpixeln, die der
/// häufigsten Randfarbe ähneln (Abstand ≤ `tolerance`), über benachbarte
/// ähnliche Pixel; diese werden durchsichtig. Pixel knapp über der Toleranz
/// am Übergang werden halb durchsichtig (weichere Kante).
/// Gibt die Zahl der entfernten Pixel zurück.
pub(crate) fn remove_background(img: &mut image::RgbaImage, tolerance: f32) -> usize {
    let Some(bg) = border_color(img) else {
        return 0;
    };
    let tol = tolerance.clamp(0.0, 1.0);
    let (w, h) = img.dimensions();
    let (wu, hu) = (w as usize, h as usize);
    let mut seen = vec![false; wu * hu];
    let mut queue = VecDeque::new();
    let similar = |img: &image::RgbaImage, x: u32, y: u32| {
        let p = img.get_pixel(x, y).0;
        p[3] == 0 || color_distance(p, bg) <= tol
    };
    let mut seed = |img: &image::RgbaImage, x: u32, y: u32, q: &mut VecDeque<(u32, u32)>| {
        let i = y as usize * wu + x as usize;
        if !seen[i] && similar(img, x, y) {
            seen[i] = true;
            q.push_back((x, y));
        }
    };
    for x in 0..w {
        seed(img, x, 0, &mut queue);
        seed(img, x, h - 1, &mut queue);
    }
    for y in 0..h {
        seed(img, 0, y, &mut queue);
        seed(img, w - 1, y, &mut queue);
    }
    let mut removed = 0;
    let mut edge = Vec::new();
    while let Some((x, y)) = queue.pop_front() {
        img.get_pixel_mut(x, y).0[3] = 0;
        removed += 1;
        let mut visit = |nx: u32, ny: u32| {
            let i = ny as usize * wu + nx as usize;
            if seen[i] {
                return;
            }
            if similar(img, nx, ny) {
                seen[i] = true;
                queue.push_back((nx, ny));
            } else {
                edge.push((nx, ny));
            }
        };
        if x > 0 {
            visit(x - 1, y);
        }
        if x + 1 < w {
            visit(x + 1, y);
        }
        if y > 0 {
            visit(x, y - 1);
        }
        if y + 1 < h {
            visit(x, y + 1);
        }
    }
    // Weiche Kante: Nachbarn knapp über der Toleranz teilweise ausblenden.
    for (x, y) in edge {
        let i = y as usize * wu + x as usize;
        if seen[i] {
            continue;
        }
        seen[i] = true;
        let p = img.get_pixel_mut(x, y);
        let d = color_distance(p.0, bg);
        if d < tol * 1.5 + 0.02 {
            p.0[3] = (f32::from(p.0[3]) * 0.5).round() as u8;
        }
    }
    removed
}

/// Schneidet `img` auf das Vieleck `poly` (Pixelkoordinaten) zu: Pixel außerhalb
/// werden durchsichtig, das Ergebnis auf das umschließende Rechteck verkleinert.
/// Gibt das Bild und die linke obere Ecke `(x0, y0)` im Original zurück.
pub(crate) fn mask_polygon(
    img: &image::RgbaImage,
    poly: &[(f32, f32)],
) -> Option<(image::RgbaImage, u32, u32)> {
    if poly.len() < 3 {
        return None;
    }
    let (w, h) = img.dimensions();
    let (mut minx, mut miny, mut maxx, mut maxy) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for &(x, y) in poly {
        minx = minx.min(x);
        miny = miny.min(y);
        maxx = maxx.max(x);
        maxy = maxy.max(y);
    }
    let x0 = minx.floor().max(0.0) as u32;
    let y0 = miny.floor().max(0.0) as u32;
    let x1 = (maxx.ceil().max(0.0) as u32).min(w);
    let y1 = (maxy.ceil().max(0.0) as u32).min(h);
    if x1 <= x0 + 1 || y1 <= y0 + 1 {
        return None;
    }
    let mut out = image::imageops::crop_imm(img, x0, y0, x1 - x0, y1 - y0).to_image();
    let mut xs = Vec::new();
    for row in 0..(y1 - y0) {
        // Gerade-Ungerade-Regel je Zeile (Pixelmitte).
        let cy = (y0 + row) as f32 + 0.5;
        xs.clear();
        for i in 0..poly.len() {
            let (ax, ay) = poly[i];
            let (bx, by) = poly[(i + 1) % poly.len()];
            if (ay <= cy) != (by <= cy) {
                xs.push(ax + (cy - ay) / (by - ay) * (bx - ax));
            }
        }
        xs.sort_by(f32::total_cmp);
        let mut inside = vec![false; (x1 - x0) as usize];
        for pair in xs.chunks_exact(2) {
            for (col, v) in inside.iter_mut().enumerate() {
                let cx = (x0 as usize + col) as f32 + 0.5;
                if cx >= pair[0] && cx < pair[1] {
                    *v = true;
                }
            }
        }
        for (col, v) in inside.iter().enumerate() {
            if !v {
                out.get_pixel_mut(col as u32, row).0[3] = 0;
            }
        }
    }
    Some((out, x0, y0))
}

/// Lasso-Punkte (Seitenpunkte) in Pixel des Originalbildes (`w`×`h`),
/// begrenzt auf den bisherigen Ausschnitt.
pub(crate) fn page_to_pixels(
    img: &ImageItem,
    w: u32,
    h: u32,
    points: &[Point],
) -> Option<Vec<(f32, f32)>> {
    // Seite → Einheitsquadrat (sichtbarer Ausschnitt) → Bildpixel.
    let inv = img.placement.inverse()?;
    let (w, h) = (w as f32, h as f32);
    let [u0, v0, u1, v1] = img.crop;
    Some(
        points
            .iter()
            .map(|p| {
                let q = inv.apply(*p);
                let x = (u0 + q.x * (u1 - u0)) * w;
                let y = (v0 + q.y * (v1 - v0)) * h;
                (x.clamp(u0 * w, u1 * w), y.clamp(v0 * h, v1 * h))
            })
            .collect(),
    )
}

fn encode_png(img: &image::RgbaImage) -> Result<Vec<u8>, String> {
    let mut data = Vec::new();
    img.write_to(
        &mut std::io::Cursor::new(&mut data),
        image::ImageFormat::Png,
    )
    .map_err(|e| e.to_string())?;
    Ok(data)
}

/// Bild um 90° (im oder gegen den Uhrzeigersinn) um seine Mitte drehen.
pub(crate) fn rotated_90(img: &ImageItem, clockwise: bool) -> ImageItem {
    let c = img.placement.apply(Point::new(0.5, 0.5));
    let angle = if clockwise {
        std::f32::consts::FRAC_PI_2
    } else {
        -std::f32::consts::FRAC_PI_2
    };
    ImageItem {
        placement: img.placement.then(Affine::rotate_about(c, angle)),
        ..img.clone()
    }
}

impl SchreibApp {
    /// Menü „Bild“ in der Auswahlleiste (genau ein Bild ausgewählt).
    pub(crate) fn image_edit_ui(&mut self, ui: &mut egui::Ui) {
        let armed = self.image_edit.free_crop.is_some();
        crate::menu_ui::menu_button(ui, "Bild", |ui| {
            if ui
                .selectable_label(armed, "Frei zuschneiden")
                .on_hover_text("Danach den gewünschten Bereich mit dem Lasso umfahren")
                .clicked()
            {
                self.arm_free_crop(!armed);
                ui.close();
            }
            ui.horizontal(|ui| {
                if ui
                    .button("90° links")
                    .on_hover_text("Um 90° gegen den Uhrzeigersinn drehen")
                    .clicked()
                {
                    self.rotate_image_90(false);
                }
                if ui
                    .button("90° rechts")
                    .on_hover_text("Um 90° im Uhrzeigersinn drehen")
                    .clicked()
                {
                    self.rotate_image_90(true);
                }
            });
            ui.separator();
            if ui
                .button("Hintergrund entfernen")
                .on_hover_text("Macht die Fläche in der Randfarbe durchsichtig (lokal)")
                .clicked()
            {
                self.remove_image_background();
                ui.close();
            }
            ui.horizontal(|ui| {
                ui.label("Toleranz");
                let mut pct = self.image_edit.tolerance * 100.0;
                if ui
                    .add(
                        crate::theme::slider(&mut pct, 1.0..=60.0)
                            .suffix(" %")
                            .max_decimals(0),
                    )
                    .changed()
                {
                    self.image_edit.tolerance = pct / 100.0;
                }
            });
        });
    }

    fn arm_free_crop(&mut self, on: bool) {
        self.lasso_up();
        self.crop_mode = false;
        if !on {
            self.image_edit.free_crop = None;
            return;
        }
        let Some((page, _, _, img)) = self.single_image() else {
            return;
        };
        if self.settings.tool != crate::settings::Tool::Lasso {
            self.set_tool(crate::settings::Tool::Lasso);
        }
        self.image_edit.free_crop = Some((page, img.id));
        // Auswahl aufheben, damit das nächste Lasso gezeichnet (nicht gezogen) wird.
        self.tab.selection = None;
        self.set_status("Bereich des Bildes mit dem Lasso umfahren", false);
    }

    pub(super) fn disarm_free_crop(&mut self) {
        self.image_edit.free_crop = None;
    }

    /// Frei zuschneiden ist scharf (Lasso zeichnet den Zuschnitt).
    pub(super) fn free_crop_armed(&self) -> bool {
        self.image_edit.free_crop.is_some()
    }

    /// Lasso fertig: Bild auf das Vieleck `points` (Seitenpunkte) zuschneiden.
    /// `true`, wenn das Lasso dafür verbraucht wurde.
    pub(super) fn finish_free_crop(&mut self, page_idx: usize, points: &[Point]) -> bool {
        let Some((target_page, id)) = self.image_edit.free_crop.take() else {
            return false;
        };
        if page_idx != target_page {
            self.set_status(
                "Zuschneiden: Bereich auf der Seite des Bildes umfahren",
                true,
            );
            return true;
        }
        let Some((li, at, img)) = self.find_image(page_idx, id) else {
            return true;
        };
        let Some(asset) = self.tab.doc.assets.get(&img.asset) else {
            self.set_status("Bilddaten fehlen", true);
            return true;
        };
        let decoded = match image::load_from_memory(&asset.data) {
            Ok(d) => d.to_rgba8(),
            Err(e) => {
                self.set_status(format!("Bild nicht lesbar: {e}"), true);
                return true;
            }
        };
        let (w, h) = decoded.dimensions();
        let Some(poly) = page_to_pixels(&img, w, h, points) else {
            return true;
        };
        let Some((cut, x0, y0)) = mask_polygon(&decoded, &poly) else {
            self.set_status("Zuschneiden: Bereich ist zu klein", true);
            return true;
        };
        let (cw, ch) = cut.dimensions();
        let region = [
            x0 as f32 / w as f32,
            y0 as f32 / h as f32,
            (x0 + cw) as f32 / w as f32,
            (y0 + ch) as f32 / h as f32,
        ];
        let placed = img.with_crop(region);
        self.replace_image_pixels(page_idx, li, at, &img, placed, &cut, "Zuschneiden");
        true
    }

    fn find_image(&self, page_idx: usize, id: ItemId) -> Option<(usize, usize, ImageItem)> {
        let page = self.tab.doc.pages.get(page_idx)?;
        for (li, layer) in page.layers.iter().enumerate() {
            for (at, item) in layer.items.iter().enumerate() {
                if let Item::Image(img) = item
                    && img.id == id
                {
                    return Some((li, at, img.clone()));
                }
            }
        }
        None
    }

    /// Ersetzt `old` durch `placed` mit den neuen Pixeln `pixels` (als PNG,
    /// ganzes Bild sichtbar). Ein Undo-Schritt.
    #[allow(clippy::too_many_arguments)]
    fn replace_image_pixels(
        &mut self,
        page_idx: usize,
        li: usize,
        at: usize,
        old: &ImageItem,
        placed: ImageItem,
        pixels: &image::RgbaImage,
        what: &str,
    ) {
        let data = match encode_png(pixels) {
            Ok(d) => d,
            Err(e) => {
                self.set_status(format!("{what} fehlgeschlagen: {e}"), true);
                return;
            }
        };
        let asset = self
            .tab
            .doc
            .add_asset(Asset::new(AssetKind::Png, "bild.png", data));
        let new = ImageItem {
            id: ItemId::new(),
            asset,
            px: [pixels.width(), pixels.height()],
            crop: if placed.crop == old.crop && placed.px == old.px {
                old.crop
            } else {
                ImageItem::FULL
            },
            ..placed
        };
        self.replace_image(page_idx, li, at, old, new, what);
    }

    fn replace_image(
        &mut self,
        page_idx: usize,
        li: usize,
        at: usize,
        old: &ImageItem,
        new: ImageItem,
        what: &str,
    ) {
        let Some(page) = self.tab.doc.pages.get(page_idx) else {
            return;
        };
        let Some(layer) = page.layers.get(li) else {
            return;
        };
        let id = new.id;
        let tx = Transaction::new(vec![Change::ReplaceItem {
            page: page.id,
            layer: layer.id,
            at,
            old: Item::Image(old.clone()),
            new: Item::Image(new),
        }]);
        self.execute_with_selection(tx, page_idx, [id].into_iter().collect(), what);
    }

    fn rotate_image_90(&mut self, clockwise: bool) {
        self.lasso_up();
        let Some((page, li, at, img)) = self.single_image() else {
            return;
        };
        let new = ImageItem {
            id: ItemId::new(),
            ..rotated_90(&img, clockwise)
        };
        self.replace_image(page, li, at, &img, new, "Drehen");
    }

    fn remove_image_background(&mut self) {
        self.lasso_up();
        self.crop_mode = false;
        let Some((page, li, at, img)) = self.single_image() else {
            return;
        };
        let Some(asset) = self.tab.doc.assets.get(&img.asset) else {
            self.set_status("Bilddaten fehlen", true);
            return;
        };
        let mut px = match image::load_from_memory(&asset.data) {
            Ok(d) => d.to_rgba8(),
            Err(e) => {
                self.set_status(format!("Bild nicht lesbar: {e}"), true);
                return;
            }
        };
        let removed = remove_background(&mut px, self.image_edit.tolerance);
        if removed == 0 {
            self.set_status("Kein einfarbiger Hintergrund am Rand gefunden", true);
            return;
        }
        // Gleiche Pixelmaße: Zuschnitt und Lage bleiben.
        let placed = img.clone();
        self.replace_image_pixels(page, li, at, &img, placed, &px, "Hintergrund entfernen");
        let pct = removed * 100 / (px.width() as usize * px.height() as usize).max(1);
        self.set_status(
            format!(
                "Hintergrund entfernt ({pct} % durchsichtig) – Rückgängig stellt ihn wieder her"
            ),
            false,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    /// Weißes Bild mit rotem Quadrat in der Mitte.
    fn sample() -> RgbaImage {
        let mut img = RgbaImage::from_pixel(40, 30, Rgba([250, 250, 250, 255]));
        for y in 10..20 {
            for x in 15..25 {
                img.put_pixel(x, y, Rgba([200, 20, 20, 255]));
            }
        }
        img
    }

    #[test]
    fn background_flood_fill_keeps_object() {
        let mut img = sample();
        // Leichtes Rauschen im Hintergrund liegt innerhalb der Toleranz.
        img.put_pixel(3, 3, Rgba([240, 245, 250, 255]));
        let removed = remove_background(&mut img, 0.15);
        assert!(removed >= 40 * 30 - 100 - 50);
        assert_eq!(img.get_pixel(0, 0).0[3], 0);
        assert_eq!(img.get_pixel(3, 3).0[3], 0);
        assert_eq!(img.get_pixel(20, 15).0, [200, 20, 20, 255]);
        // Ohne Toleranz bleibt das abweichende Pixel stehen.
        let mut img = sample();
        img.put_pixel(3, 3, Rgba([180, 180, 180, 255]));
        remove_background(&mut img, 0.01);
        assert_eq!(img.get_pixel(3, 3).0[3], 255);
    }

    #[test]
    fn enclosed_background_colour_is_kept() {
        // Weißes Loch innerhalb eines Rahmens wird nicht erreicht.
        let mut img = RgbaImage::from_pixel(20, 20, Rgba([255, 255, 255, 255]));
        for i in 5..15 {
            for (x, y) in [(i, 5), (i, 14), (5, i), (14, i)] {
                img.put_pixel(x, y, Rgba([0, 0, 0, 255]));
            }
        }
        remove_background(&mut img, 0.1);
        assert_eq!(img.get_pixel(0, 0).0[3], 0);
        assert_eq!(img.get_pixel(10, 10).0[3], 255);
        assert_eq!(img.get_pixel(5, 5).0[3], 255);
    }

    #[test]
    fn polygon_mask_crops_and_clears_outside() {
        let img = sample();
        // Dreieck.
        let poly = [(10.0, 5.0), (30.0, 5.0), (10.0, 25.0)];
        let (cut, x0, y0) = mask_polygon(&img, &poly).unwrap();
        assert_eq!((x0, y0), (10, 5));
        assert_eq!(cut.dimensions(), (20, 20));
        // Oben links innen, unten rechts außen.
        assert_eq!(cut.get_pixel(1, 1).0[3], 255);
        assert_eq!(cut.get_pixel(18, 18).0[3], 0);
        assert!(mask_polygon(&img, &poly[..2]).is_none());
        assert!(mask_polygon(&img, &[(1.0, 1.0), (1.2, 1.0), (1.0, 1.2)]).is_none());
    }

    #[test]
    fn lasso_on_page_maps_to_image_pixels() {
        // 40×30 px, 80 pt breit, Mitte (100, 100): links oben bei (60, 70).
        let mut img = ImageItem::new(
            ink_core::asset::AssetId::of(b"x"),
            [40, 30],
            Point::new(100.0, 100.0),
            80.0,
        );
        let pts = [
            Point::new(100.0, 70.0),
            Point::new(200.0, 70.0),
            Point::new(200.0, 130.0),
            Point::new(100.0, 130.0),
        ];
        let px = page_to_pixels(&img, 40, 30, &pts).unwrap();
        // Rechte Hälfte, rechts auf das Bild begrenzt.
        assert!((px[0].0 - 20.0).abs() < 1e-3 && px[0].1.abs() < 1e-3);
        assert!((px[1].0 - 40.0).abs() < 1e-3);
        assert!((px[2].1 - 30.0).abs() < 1e-3);
        let (cut, x0, _) = mask_polygon(&sample(), &px).unwrap();
        assert_eq!((x0, cut.width()), (20, 20));
        // Mit Zuschnitt (rechte Hälfte sichtbar) liegt dieselbe Stelle anders.
        img = img.with_crop([0.5, 0.0, 1.0, 1.0]);
        let px = page_to_pixels(&img, 40, 30, &[img.placement.apply(Point::ZERO)]).unwrap();
        assert!((px[0].0 - 20.0).abs() < 1e-2);
    }

    #[test]
    fn rotating_four_times_restores_placement() {
        let img = ImageItem::new(
            ink_core::asset::AssetId::of(b"x"),
            [40, 30],
            Point::new(100.0, 100.0),
            80.0,
        );
        let once = rotated_90(&img, true);
        let c0 = img.placement.apply(Point::new(0.5, 0.5));
        let c1 = once.placement.apply(Point::new(0.5, 0.5));
        assert!(c0.distance(c1) < 1e-3);
        // Nach einer Drehung liegt die obere linke Ecke rechts oben.
        let tl = once.placement.apply(Point::ZERO);
        assert!(tl.x > c0.x && tl.y < c0.y);
        let mut r = img.clone();
        for _ in 0..4 {
            r = rotated_90(&r, false);
        }
        assert!((r.placement.a - img.placement.a).abs() < 1e-3);
        assert!((r.placement.tx - img.placement.tx).abs() < 1e-2);
    }
}
